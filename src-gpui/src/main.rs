// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod add_cluster_state;
mod bridge;
pub mod components;
pub mod icons;
pub mod navigation;
mod shell;
mod state;
pub mod theme;
pub mod views;
mod watch_state;

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use gpui::{
    Anchor, AnyElement, App, Bounds, ClipboardItem, Context, CursorStyle, DismissEvent,
    FocusHandle, Focusable, FontWeight, KeyDownEvent, MouseButton, MouseMoveEvent,
    PathPromptOptions, Pixels, Point, Rgba, SharedString, Window, WindowAppearance, WindowBounds,
    WindowDecorations, WindowOptions, anchored, deferred, div, point, prelude::*, px, size,
};
use lucide_icons::Icon;
use orbit_core::config::OrbitConfig;
use orbit_core::kubernetes::logs::{format_logs_as_csv, format_logs_as_json};
use orbit_core::kubernetes::models::ClusterInfo;
use tokio::sync::mpsc;

use crate::bridge::{ClusterBridge, start_cluster_bridge};
use crate::components::{
    ActionToastKind, ActionToastState, ActiveShellDrawer, AddClusterInputs,
    AddClusterModalCallbacks, CommandPaletteAction, CommandPaletteCallbacks, CommandPaletteState,
    ConfirmDialogCallbacks,
    ConfirmDialogKeyResult, ConfirmDialogState, ContextMenuEntry, ContextMenuState,
    InlineEditCommit, InlineEditState, InlineEditViewProps, MACOS_TRAFFIC_LIGHT_Y,
    NotificationCenterState, NotificationDrawerCallbacks,
    NotificationSeverity, PortForwardInputs, PortForwardModalCallbacks, PortForwardModalField,
    PortForwardModalKeyResult, PortForwardModalState, PortForwardResourceOption,
    ProfileDrawerCallbacks, ResourceDrawerState, TITLEBAR_CONTROL_HEIGHT, TabBarCallbacks,
    TabContextMenuCallbacks, TabPickerCallbacks, TextInputProps, TextTooltip, TitlebarSlots,
    WorkloadActionDialogState, WorkloadActionModalCallbacks, WorkloadActionModalKeyResult,
    WorkloadActionModalState, build_command_palette_items, build_popup_menu,
    build_tab_context_menu_entries, clear_text_input, create_text_input_state,
    extract_ports_from_deployment, extract_ports_from_pod, extract_ports_from_replicaset,
    extract_ports_from_service, extract_ports_from_statefulset, focus_and_select_all_text_input,
    notifications_tooltip,
    parse_hex_color, render_action_toast_overlay, render_add_cluster_modal,
    render_command_palette_overlay, render_confirm_dialog, render_context_menu_overlay,
    render_custom_titlebar, render_notification_drawer, render_port_forward_modal,
    render_profile_drawer, render_tab_resource_picker_overlay, render_text_input,
    render_workload_action_modal, render_workspace_tab_bar, resolve_window_chrome_style,
    text_input_focus_handle,
};
use crate::icons::{render_icon, theme_mode_icon, theme_mode_tooltip};
use crate::navigation::{
    ACTIVITY_BAR_WIDTH, EditTabTarget, LogsTabTarget, SidebarCategory, SidebarLayoutState,
    WorkspaceTab, WorkspaceView,
};
use crate::shell::coordinator::*;
use crate::state::{
    AddClusterFieldId, AddClusterKeyResult, AddClusterModalState, ClusterBridgeCommand,
    ClusterBridgeEvent,
    ClusterConnectionState, ClusterSwitcherState, EventsLoadStatus, NamespaceFilterState,
    NamespaceLoadStatus, PortForwardsLoadStatus, TabDropPosition,
    WorkloadActionKind, WorkspaceResourcesState, WorkspaceTabsState,
};
use crate::theme::{OrbitTheme, ThemeMode, apply_text_step, sync_native_titlebar_appearance};

pub const MAX_EVENTS_PER_FRAME_BATCH: usize = 128;
pub const FRAME_PACING_INTERVAL: std::time::Duration = std::time::Duration::from_millis(16);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BatchApplySummary {
    pub should_notify: bool,
    pub pure_watch_batch: bool,
}

pub(crate) fn log_event_affects_active_tab(
    active_tab: Option<&WorkspaceTab>,
    outcome: &LogBridgeApplyOutcome,
) -> bool {
    let Some(ref target) = outcome.updated_target else {
        return false;
    };
    matches!(active_tab, Some(WorkspaceTab::Logs(active)) if active == target)
}

/// Drains `first` plus up to `max_batch - 1` immediately ready events from `event_rx`
/// so bursts are applied inside a single GPUI entity update and render pass.
pub fn drain_ready_events(
    event_rx: &mut mpsc::UnboundedReceiver<ClusterBridgeEvent>,
    first: ClusterBridgeEvent,
    max_batch: usize,
) -> Vec<ClusterBridgeEvent> {
    let cap = max_batch.max(1);
    let mut batch = Vec::with_capacity(cap.min(MAX_EVENTS_PER_FRAME_BATCH));
    batch.push(first);
    while batch.len() < cap {
        match event_rx.try_recv() {
            Ok(next) => batch.push(next),
            Err(_) => break,
        }
    }
    batch
}

/// Returns the remaining 60 FPS pacing sleep duration only for pure watch-update batches
/// that triggered a visible UI refresh. User-action events always flush immediately.
pub fn should_pace_after_batch(
    summary: BatchApplySummary,
    elapsed_since_last_flush: std::time::Duration,
) -> Option<std::time::Duration> {
    if summary.pure_watch_batch
        && summary.should_notify
        && elapsed_since_last_flush < FRAME_PACING_INTERVAL
    {
        Some(FRAME_PACING_INTERVAL.saturating_sub(elapsed_since_last_flush))
    } else {
        None
    }
}

gpui::actions!(orbit_shell, [OpenCommandPalette, ToggleSidebar]);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlobalWorkspaceShortcut {
    ToggleCommandPalette,
    ToggleSidebar,
    FocusSearch,
    RefreshWorkspace,
}

pub fn primary_shortcut_label_for_os(key: &str, is_macos: bool) -> String {
    if is_macos {
        format!("⌘{key}")
    } else {
        format!("Ctrl+{key}")
    }
}

pub fn primary_shortcut_label(key: &str) -> String {
    primary_shortcut_label_for_os(key, cfg!(target_os = "macos"))
}

pub fn resolve_global_workspace_shortcut(
    key: &str,
    key_char: Option<&str>,
    ctrl: bool,
    platform: bool,
    alt: bool,
    text_input_focused: bool,
) -> Option<GlobalWorkspaceShortcut> {
    let has_primary_mod = (ctrl || platform) && !alt;
    if has_primary_mod && key.eq_ignore_ascii_case("k") {
        return Some(GlobalWorkspaceShortcut::ToggleCommandPalette);
    }
    if has_primary_mod && key.eq_ignore_ascii_case("b") {
        return Some(GlobalWorkspaceShortcut::ToggleSidebar);
    }
    if text_input_focused || ctrl || platform || alt {
        return None;
    }
    if key == "/" || key_char == Some("/") {
        return Some(GlobalWorkspaceShortcut::FocusSearch);
    }
    if key.eq_ignore_ascii_case("r") || key_char.is_some_and(|c| c.eq_ignore_ascii_case("r")) {
        return Some(GlobalWorkspaceShortcut::RefreshWorkspace);
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellFocusTarget {
    ShellRoot,
    PickerSearch,
    NamespaceSearch,
}

pub const fn focus_target_for_picker_transition(picker_open: bool) -> ShellFocusTarget {
    if picker_open {
        ShellFocusTarget::PickerSearch
    } else {
        ShellFocusTarget::ShellRoot
    }
}

pub const fn focus_target_for_namespace_dropdown_transition(
    dropdown_open: bool,
) -> ShellFocusTarget {
    if dropdown_open {
        ShellFocusTarget::NamespaceSearch
    } else {
        ShellFocusTarget::ShellRoot
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct StatusPresentation {
    pub status_label: &'static str,
    pub color: Rgba,
    pub pill_label: String,
}

pub fn format_cluster_status(
    state: &ClusterSwitcherState,
    theme: &OrbitTheme,
) -> StatusPresentation {
    match &state.connection_state {
        ClusterConnectionState::Disconnected => StatusPresentation {
            status_label: "Disconnected",
            color: theme.text.muted,
            pill_label: "Select Cluster".to_string(),
        },
        ClusterConnectionState::Connecting { display_name, .. } => StatusPresentation {
            status_label: "Connecting",
            color: theme.semantic.warning.solid,
            pill_label: display_name.clone(),
        },
        ClusterConnectionState::Connected { display_name, .. } => StatusPresentation {
            status_label: "Connected",
            color: theme.semantic.success.solid,
            pill_label: display_name.clone(),
        },
        ClusterConnectionState::Unreachable { display_name, .. } => StatusPresentation {
            status_label: "Unreachable",
            color: theme.semantic.danger.solid,
            pill_label: display_name.clone(),
        },
        ClusterConnectionState::Error { display_name, .. } => StatusPresentation {
            status_label: "Error",
            color: theme.semantic.danger.solid,
            pill_label: display_name
                .clone()
                .unwrap_or_else(|| "Select Cluster".to_string()),
        },
    }
}

fn cluster_display_label(cluster: &ClusterInfo) -> String {
    cluster
        .alias
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| cluster.name.clone())
}

fn cluster_dot_color(cluster: &ClusterInfo, theme: &OrbitTheme) -> Rgba {
    cluster
        .color
        .as_deref()
        .map(str::trim)
        .and_then(parse_hex_color)
        .unwrap_or_else(|| {
            if cluster.status == "healthy" {
                theme.semantic.success.solid
            } else {
                theme.text.muted
            }
        })
}

fn apply_theme(updated: OrbitTheme, window: &mut Window, cx: &mut App) {
    let bg = updated.style.window_background;
    sync_native_titlebar_appearance(window, &updated);
    crate::theme::kit_bridge::sync_kit_theme(&updated, cx);
    cx.set_global(updated);
    window.set_background_appearance(bg);
}

pub fn nav_item_icon_color(_view: WorkspaceView, is_active: bool, theme: &OrbitTheme) -> Rgba {
    let nav = theme.nav_selection();
    if is_active {
        nav.active_fg
    } else {
        nav.inactive_fg
    }
}

pub const fn should_show_header_kind_badge(_view: WorkspaceView) -> bool {
    false
}

pub const fn should_render_workspace_view_header(
    view: WorkspaceView,
    has_active_logs_tab: bool,
) -> bool {
    !matches!(view, WorkspaceView::Settings) || has_active_logs_tab
}

pub const fn is_full_bleed_table_view(view: WorkspaceView) -> bool {
    matches!(
        view,
        WorkspaceView::Namespaces
            | WorkspaceView::Deployments
            | WorkspaceView::StatefulSets
            | WorkspaceView::DaemonSets
            | WorkspaceView::ReplicaSets
            | WorkspaceView::Jobs
            | WorkspaceView::CronJobs
            | WorkspaceView::Pods
            | WorkspaceView::Services
            | WorkspaceView::Ingresses
            | WorkspaceView::PortForward
            | WorkspaceView::ConfigMaps
            | WorkspaceView::Secrets
            | WorkspaceView::PersistentVolumes
            | WorkspaceView::PersistentVolumeClaims
            | WorkspaceView::NetworkPolicies
            | WorkspaceView::PodSecurity
            | WorkspaceView::ResourceQuotas
            | WorkspaceView::Hpas
            | WorkspaceView::StorageClasses
            | WorkspaceView::SecurityOverview
            | WorkspaceView::AdmissionWebhooks
            | WorkspaceView::Nodes
            | WorkspaceView::Events
    )
}

#[derive(Debug, Clone, Copy, Default)]
pub struct WorkspaceLoadingFlags {
    pub overview: bool,
    pub workloads_overview: bool,
    pub namespaces: bool,
    pub deployments: bool,
    pub statefulsets: bool,
    pub daemonsets: bool,
    pub replicasets: bool,
    pub jobs: bool,
    pub cronjobs: bool,
    pub pods: bool,
    pub services: bool,
    pub ingresses: bool,
    pub port_forwards: bool,
    pub configmaps: bool,
    pub secrets: bool,
    pub persistent_volumes: bool,
    pub persistent_volume_claims: bool,
    pub storage_overview: bool,
    pub network_policies: bool,
    pub pod_security: bool,
    pub resource_quotas: bool,
    pub hpas: bool,
    pub storage_classes: bool,
    pub security_overview: bool,
    pub admission_webhooks: bool,
    pub nodes: bool,
    pub events: bool,
}

pub const fn is_workspace_view_loading(
    active_view: WorkspaceView,
    loading: WorkspaceLoadingFlags,
) -> bool {
    match active_view {
        WorkspaceView::Overview => loading.overview,
        WorkspaceView::WorkloadsOverview => loading.workloads_overview,
        WorkspaceView::Namespaces => loading.namespaces,
        WorkspaceView::Deployments => loading.deployments,
        WorkspaceView::StatefulSets => loading.statefulsets,
        WorkspaceView::DaemonSets => loading.daemonsets,
        WorkspaceView::ReplicaSets => loading.replicasets,
        WorkspaceView::Jobs => loading.jobs,
        WorkspaceView::CronJobs => loading.cronjobs,
        WorkspaceView::Pods => loading.pods,
        WorkspaceView::Services => loading.services,
        WorkspaceView::Ingresses => loading.ingresses,
        WorkspaceView::PortForward => loading.port_forwards,
        WorkspaceView::ConfigMaps => loading.configmaps,
        WorkspaceView::Secrets => loading.secrets,
        WorkspaceView::PersistentVolumes => loading.persistent_volumes,
        WorkspaceView::PersistentVolumeClaims => loading.persistent_volume_claims,
        WorkspaceView::StorageOverview => loading.storage_overview,
        WorkspaceView::NetworkPolicies => loading.network_policies,
        WorkspaceView::PodSecurity => loading.pod_security,
        WorkspaceView::ResourceQuotas => loading.resource_quotas,
        WorkspaceView::Hpas => loading.hpas,
        WorkspaceView::StorageClasses => loading.storage_classes,
        WorkspaceView::SecurityOverview => loading.security_overview,
        WorkspaceView::AdmissionWebhooks => loading.admission_webhooks,
        WorkspaceView::Nodes => loading.nodes,
        WorkspaceView::Events => loading.events,
        _ => false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShellChromeLayout {
    #[cfg(test)]
    pub show_activity_brand_badge: bool,
    pub show_activity_settings_btn: bool,
    #[cfg(test)]
    pub show_header_settings_btn: bool,
    #[cfg(test)]
    pub show_footer_settings_btn: bool,
    #[cfg(test)]
    pub show_footer_sidebar_width_debug: bool,
    #[cfg(test)]
    pub show_header_breadcrumb: bool,
    #[cfg(test)]
    pub show_footer_breadcrumb: bool,
    #[cfg(test)]
    pub show_sidebar_panel_collapse_btn: bool,
    #[cfg(test)]
    pub show_header_sidebar_toggle_btn: bool,
}

pub const ORBIT_SHELL_CHROME: ShellChromeLayout = ShellChromeLayout {
    #[cfg(test)]
    show_activity_brand_badge: false,
    show_activity_settings_btn: true,
    #[cfg(test)]
    show_header_settings_btn: false,
    #[cfg(test)]
    show_footer_settings_btn: false,
    #[cfg(test)]
    show_footer_sidebar_width_debug: false,
    #[cfg(test)]
    show_header_breadcrumb: false,
    #[cfg(test)]
    show_footer_breadcrumb: false,
    #[cfg(test)]
    show_sidebar_panel_collapse_btn: false,
    #[cfg(test)]
    show_header_sidebar_toggle_btn: false,
};

pub const fn dropdown_chevron_icon(is_open: bool) -> Icon {
    if is_open {
        Icon::ChevronUp
    } else {
        Icon::ChevronDown
    }
}

pub struct NamespaceTriggerPresentation {
    pub label: String,
    pub is_loading: bool,
    pub is_error: bool,
    pub is_filtered: bool,
    pub indicator_color: Rgba,
}

pub fn namespace_trigger_presentation(
    namespaces: &NamespaceFilterState,
    active_view: Option<WorkspaceView>,
    theme: &OrbitTheme,
) -> NamespaceTriggerPresentation {
    let is_loading = namespaces.status == NamespaceLoadStatus::Loading;
    let is_error = namespaces.status == NamespaceLoadStatus::Error;
    let view_filter = active_view
        .filter(|view| view.supports_namespace_filter())
        .map(|view| namespaces.view_filter(view));
    let is_filtered = view_filter.is_some_and(|filter| !filter.is_all_namespaces());
    let indicator_color = if is_error {
        theme.semantic.danger.solid
    } else if is_loading {
        theme.semantic.warning.solid
    } else if is_filtered {
        theme.accent.accent
    } else {
        theme.text.secondary
    };

    NamespaceTriggerPresentation {
        label: view_filter
            .map(|filter| filter.summary_label())
            .unwrap_or_else(|| "All Namespaces".to_string()),
        is_loading,
        is_error,
        is_filtered,
        indicator_color,
    }
}

pub fn should_show_in_view_namespace_trigger(
    connection_state: &ClusterConnectionState,
    active_tab: Option<&navigation::WorkspaceTab>,
) -> bool {
    matches!(connection_state, ClusterConnectionState::Connected { .. })
        && active_tab.is_some_and(navigation::WorkspaceTab::supports_namespace_filter)
}

pub fn dismiss_cluster_dropdown_on_escape(key: &str, state: &mut ClusterSwitcherState) -> bool {
    if key.eq_ignore_ascii_case("escape") && state.dropdown_open {
        state.close_dropdown();
        return true;
    }
    false
}

pub fn dropdown_can_disconnect(state: &ClusterSwitcherState) -> bool {
    state.active_cluster_id.is_some()
        || matches!(
            state.connection_state,
            ClusterConnectionState::Connecting { .. }
                | ClusterConnectionState::Unreachable { .. }
                | ClusterConnectionState::Error {
                    cluster_id: Some(_),
                    ..
                }
        )
}

pub fn build_cluster_sidebar_context_menu_entries(
    is_active: bool,
    can_reconnect: bool,
    on_connect: impl 'static + Fn(&mut Window, &mut App),
    on_reconnect: impl 'static + Fn(&mut Window, &mut App),
    on_disconnect: impl 'static + Fn(&mut Window, &mut App),
) -> Vec<ContextMenuEntry> {
    if is_active {
        vec![
            ContextMenuEntry::Item(
                crate::components::ContextMenuItem::new("cluster-reconnect", "Reconnect")
                    .icon(Icon::RefreshCw)
                    .disabled(!can_reconnect)
                    .on_select(on_reconnect),
            ),
            ContextMenuEntry::Separator,
            ContextMenuEntry::Item(
                crate::components::ContextMenuItem::new("cluster-disconnect", "Disconnect")
                    .icon(Icon::Unplug)
                    .danger(true)
                    .on_select(on_disconnect),
            ),
        ]
    } else {
        vec![ContextMenuEntry::Item(
            crate::components::ContextMenuItem::new("cluster-connect", "Connect")
                .icon(Icon::Server)
                .on_select(on_connect),
        )]
    }
}

pub const ORBIT_GITHUB_REPO_URL: &str = "https://github.com/vantoan1511/orbit";

pub struct OrbitShell {
    state: ClusterSwitcherState,
    sidebar: SidebarLayoutState,
    resources: WorkspaceResourcesState,
    drawer: ResourceDrawerState,
    tabs: WorkspaceTabsState,
    log_tabs: HashMap<LogsTabTarget, views::logs::LogViewerState>,
    next_log_stream_id: u64,
    edit_tabs: HashMap<EditTabTarget, views::edit::EditTabEntry>,
    next_edit_request_id: u64,
    pending_edit_close: Option<(views::edit::PendingCloseTabsAction, ConfirmDialogState)>,
    focus_handle: FocusHandle,
    namespace_search_input: gpui::Entity<gpui::component::input::InputState>,
    picker_search_input: gpui::Entity<gpui::component::input::InputState>,
    inline_edit: InlineEditState,
    inline_edit_input: gpui::Entity<gpui::component::input::InputState>,
    suppress_inline_edit_blur: std::rc::Rc<std::cell::Cell<bool>>,
    log_search_focus: FocusHandle,
    _search_input_subscriptions: Vec<gpui::Subscription>,
    command_palette: CommandPaletteState,
    command_palette_focus: FocusHandle,
    command_tx: mpsc::UnboundedSender<ClusterBridgeCommand>,
    enable_experience_features: bool,
    resolved_system_is_dark: bool,
    settings_error: Option<String>,
    settings_dropdown: views::settings::SettingsDropdownState,
    context_menu: ContextMenuState,
    add_cluster: AddClusterModalState,
    add_cluster_inputs: Option<AddClusterInputs>,
    add_cluster_subscriptions: Vec<gpui::Subscription>,
    workload_action_modal: WorkloadActionModalState,
    port_forward_modal: Option<PortForwardModalState>,
    port_forward_inputs: Option<PortForwardInputs>,
    port_forward_subscriptions: Vec<gpui::Subscription>,
    table_subscriptions: Vec<gpui::Subscription>,
    action_toast: ActionToastState,
    active_shell_drawer: ActiveShellDrawer,
    notifications: NotificationCenterState,
    table_preferences: orbit_core::config::PersistedTablePreferences,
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
                            if let Some((toast_id, toast_kind, refresh_cmds)) =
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
                                shell.schedule_toast_dismiss(toast_id, toast_kind, cx);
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
                            }
                            apply_log_bridge_event(
                                &mut shell.log_tabs,
                                shell.state.active_cluster_id.as_deref(),
                                &event,
                            );
                            if let Some((toast_info, edit_cmds)) = apply_edit_bridge_event(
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
                                if let Some((toast_id, toast_kind)) = toast_info {
                                    shell.schedule_toast_dismiss(toast_id, toast_kind, cx);
                                }
                            }
                            if let Some((pf_cmds, toast_info)) = apply_port_forward_event(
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
                                if let Some((toast_id, toast_kind)) = toast_info {
                                    shell.schedule_toast_dismiss(toast_id, toast_kind, cx);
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
    fn new_for_test(config: &OrbitConfig, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (command_tx, _event_rx) = tokio::sync::mpsc::unbounded_channel();
        Self::new_inner(config, command_tx, window, cx)
    }

    fn new_inner(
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
            focus_handle,
            namespace_search_input,
            picker_search_input,
            inline_edit: InlineEditState::default(),
            inline_edit_input,
            suppress_inline_edit_blur: std::rc::Rc::new(std::cell::Cell::new(false)),
            log_search_focus: cx.focus_handle(),
            _search_input_subscriptions: vec![namespace_sub, picker_sub, inline_edit_sub],
            command_palette: CommandPaletteState::default(),
            command_palette_focus: cx.focus_handle(),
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
            notifications: NotificationCenterState::default(),
            table_preferences: config.table_preferences(),
        };
        shell.hydrate_exemplar_tables();
        shell
    }

    fn open_add_cluster_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.close_dropdown();
        self.resources.namespaces.close_dropdown();
        self.settings_dropdown.close();
        self.context_menu.close();
        self.add_cluster.open(&self.state.clusters);
        self.init_add_cluster_inputs(window, cx);
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    fn init_add_cluster_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use gpui::component::input::InputEvent;

        let inputs = AddClusterInputs::new(window, cx);
        let mut subscriptions = Vec::with_capacity(12);

        for (field, entity) in inputs.multi_line_fields() {
            let sub = cx.subscribe_in(
                entity,
                window,
                move |shell, input, event: &InputEvent, _window, cx| match event {
                    InputEvent::Change => {
                        let value = input.read(cx).value().to_string();
                        shell.add_cluster.set_field_text(field, value);
                        cx.notify();
                    }
                    InputEvent::Focus => {
                        shell.add_cluster.focused_field = Some(field);
                    }
                    InputEvent::PressEnter { .. } | InputEvent::Blur => {}
                },
            );
            subscriptions.push(sub);
        }

        for (field, entity) in inputs.single_line_fields() {
            let sub = cx.subscribe_in(
                entity,
                window,
                move |shell, input, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => {
                        let value = input.read(cx).value().to_string();
                        shell.add_cluster.set_field_text(field, value);
                        cx.notify();
                    }
                    InputEvent::Focus => {
                        shell.add_cluster.focused_field = Some(field);
                    }
                    InputEvent::PressEnter { .. } => {
                        if field == AddClusterFieldId::TagInput {
                            shell.add_cluster.commit_tag_input();
                            if let Some(inputs) = &shell.add_cluster_inputs {
                                inputs.clear_tag_input(window, cx);
                            }
                            cx.notify();
                        } else if shell.add_cluster.can_submit() {
                            shell.submit_add_cluster(cx);
                        }
                    }
                    InputEvent::Blur => {}
                },
            );
            subscriptions.push(sub);
        }

        self.add_cluster_inputs = Some(inputs);
        self.add_cluster_subscriptions = subscriptions;
    }

    fn close_add_cluster_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.add_cluster.close();
        self.add_cluster_inputs = None;
        self.add_cluster_subscriptions.clear();
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    fn browse_kubeconfig_file(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let paths_rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Select Kubeconfig File".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths_rx.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let path_str = path.to_string_lossy().to_string();
            let read_result = cx
                .background_executor()
                .spawn(async move {
                    std::fs::read_to_string(&path)
                        .map_err(|e| format!("Failed to read kubeconfig file: {e}"))
                })
                .await;
            let _ = this.update(cx, |shell, cx| {
                shell.add_cluster.set_file_loaded(path_str, read_result);
                cx.notify();
            });
        })
        .detach();
    }

    fn paste_into_add_cluster(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return;
        };
        self.add_cluster.set_yaml_content(text.clone());
        if let Some(inputs) = &self.add_cluster_inputs {
            inputs.sync_yaml_content(&text, window, cx);
        }
        cx.notify();
    }

    fn submit_add_cluster(&mut self, cx: &mut Context<Self>) {
        if self.add_cluster.is_submitting {
            return;
        }
        match self.add_cluster.build_request() {
            Ok(req) => {
                self.add_cluster.is_submitting = true;
                self.add_cluster.submit_error = None;
                self.dispatch_command(ClusterBridgeCommand::AddCluster(req));
                cx.notify();
            }
            Err(err) => {
                self.add_cluster.submit_error = Some(err);
                cx.notify();
            }
        }
    }

    fn render_add_cluster_modal_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.add_cluster.is_open {
            return None;
        }
        let inputs = self.add_cluster_inputs.as_ref()?;
        let theme = OrbitTheme::get(cx).clone();
        let entity = cx.entity().clone();

        let callbacks = AddClusterModalCallbacks {
            on_close: {
                let e = entity.clone();
                std::rc::Rc::new(move |window, cx| {
                    e.update(cx, |shell, cx| {
                        shell.close_add_cluster_modal(window, cx);
                    });
                })
            },
            on_select_tab: {
                let e = entity.clone();
                std::rc::Rc::new(move |tab, window, cx| {
                    e.update(cx, |shell, cx| {
                        shell.add_cluster.set_tab(tab);
                        if let Some(field) = shell.add_cluster.focused_field {
                            if let Some(inputs) = &shell.add_cluster_inputs {
                                inputs.focus_field(field, window, cx);
                            }
                        } else {
                            shell.focus_handle.focus(window, cx);
                        }
                        cx.notify();
                    });
                })
            },
            on_browse_file: {
                let e = entity.clone();
                std::rc::Rc::new(move |window, cx| {
                    e.update(cx, |shell, cx| {
                        shell.browse_kubeconfig_file(window, cx);
                    });
                })
            },
            on_paste_yaml: {
                let e = entity.clone();
                std::rc::Rc::new(move |window, cx| {
                    e.update(cx, |shell, cx| {
                        shell.paste_into_add_cluster(window, cx);
                    });
                })
            },
            on_clear_yaml: {
                let e = entity.clone();
                std::rc::Rc::new(move |window, cx| {
                    e.update(cx, |shell, cx| {
                        shell.add_cluster.set_yaml_content(String::new());
                        if let Some(inputs) = &shell.add_cluster_inputs {
                            inputs.sync_yaml_content("", window, cx);
                        }
                        cx.notify();
                    });
                })
            },
            on_select_auth_type: {
                let e = entity.clone();
                std::rc::Rc::new(move |auth, _, cx| {
                    e.update(cx, |shell, cx| {
                        shell.add_cluster.set_manual_auth_type(auth);
                        cx.notify();
                    });
                })
            },
            on_toggle_insecure_tls: {
                let e = entity.clone();
                std::rc::Rc::new(move |_, cx| {
                    e.update(cx, |shell, cx| {
                        shell.add_cluster.toggle_insecure_skip_tls();
                        cx.notify();
                    });
                })
            },
            on_toggle_context: {
                let e = entity.clone();
                std::rc::Rc::new(move |name, _, cx| {
                    e.update(cx, |shell, cx| {
                        shell.add_cluster.toggle_context(&name);
                        cx.notify();
                    });
                })
            },
            on_select_all_contexts: {
                let e = entity.clone();
                std::rc::Rc::new(move |_, cx| {
                    e.update(cx, |shell, cx| {
                        shell.add_cluster.select_all_contexts();
                        cx.notify();
                    });
                })
            },
            on_deselect_all_contexts: {
                let e = entity.clone();
                std::rc::Rc::new(move |_, cx| {
                    e.update(cx, |shell, cx| {
                        shell.add_cluster.deselect_all_contexts();
                        cx.notify();
                    });
                })
            },
            on_toggle_customization: {
                let e = entity.clone();
                std::rc::Rc::new(move |_, cx| {
                    e.update(cx, |shell, cx| {
                        shell.add_cluster.customization_expanded =
                            !shell.add_cluster.customization_expanded;
                        cx.notify();
                    });
                })
            },
            on_select_color: {
                let e = entity.clone();
                std::rc::Rc::new(move |color, _, cx| {
                    e.update(cx, |shell, cx| {
                        shell.add_cluster.color = color;
                        cx.notify();
                    });
                })
            },
            on_add_tag: {
                let e = entity.clone();
                std::rc::Rc::new(move |window, cx| {
                    e.update(cx, |shell, cx| {
                        shell.add_cluster.commit_tag_input();
                        if let Some(inputs) = &shell.add_cluster_inputs {
                            inputs.clear_tag_input(window, cx);
                        }
                        cx.notify();
                    });
                })
            },
            on_remove_tag: {
                let e = entity.clone();
                std::rc::Rc::new(move |tag, _, cx| {
                    e.update(cx, |shell, cx| {
                        shell.add_cluster.remove_tag(&tag);
                        cx.notify();
                    });
                })
            },
            on_toggle_switch_context: {
                let e = entity.clone();
                std::rc::Rc::new(move |_, cx| {
                    e.update(cx, |shell, cx| {
                        shell.add_cluster.switch_context = !shell.add_cluster.switch_context;
                        cx.notify();
                    });
                })
            },
            on_submit: {
                let e = entity.clone();
                std::rc::Rc::new(move |_, cx| {
                    e.update(cx, |shell, cx| {
                        shell.submit_add_cluster(cx);
                    });
                })
            },
        };

        Some(render_add_cluster_modal(
            &self.add_cluster,
            inputs,
            &theme,
            &callbacks,
        ))
    }

    fn active_cluster_context_and_name(&self) -> Option<(String, String)> {
        let cluster_id = self.state.active_cluster_id.clone()?;
        let display_name = self.state.cluster_display_name(&cluster_id);
        Some((cluster_id, display_name))
    }

    fn open_scale_modal(
        &mut self,
        kind: &str,
        namespace: &str,
        name: &str,
        current_replicas: i32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((_, cluster_name)) = self.active_cluster_context_and_name() else {
            return;
        };
        self.state.close_dropdown();
        self.resources.namespaces.close_dropdown();
        self.context_menu.close();
        self.workload_action_modal.open_scale(
            cluster_name,
            kind,
            namespace,
            name,
            current_replicas,
        );
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    fn open_delete_confirm_modal(
        &mut self,
        kind: &str,
        namespace: Option<&str>,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((_, cluster_name)) = self.active_cluster_context_and_name() else {
            return;
        };
        self.state.close_dropdown();
        self.resources.namespaces.close_dropdown();
        self.context_menu.close();
        self.workload_action_modal.open_confirm(
            cluster_name,
            WorkloadActionKind::Delete,
            kind,
            namespace.unwrap_or_default(),
            name,
        );
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    fn open_restart_confirm_modal(
        &mut self,
        action: WorkloadActionKind,
        kind: &str,
        namespace: &str,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((_, cluster_name)) = self.active_cluster_context_and_name() else {
            return;
        };
        self.state.close_dropdown();
        self.resources.namespaces.close_dropdown();
        self.context_menu.close();
        self.workload_action_modal
            .open_confirm(cluster_name, action, kind, namespace, name);
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    fn trigger_cronjob_now(&mut self, namespace: &str, name: &str, cx: &mut Context<Self>) {
        let Some(cluster_id) = self.state.active_cluster_id.clone() else {
            return;
        };
        self.dispatch_command(ClusterBridgeCommand::TriggerCronJob {
            cluster_id,
            namespace: namespace.to_string(),
            name: name.to_string(),
        });
        cx.notify();
    }

    fn submit_workload_action_modal(&mut self, cx: &mut Context<Self>) {
        let Some(cluster_id) = self.state.active_cluster_id.clone() else {
            return;
        };
        let cmd = match &self.workload_action_modal.dialog {
            WorkloadActionDialogState::Closed => return,
            WorkloadActionDialogState::Scale(scale) => {
                if !scale.can_submit() {
                    return;
                }
                let Some(replicas) = scale.parsed_replicas() else {
                    return;
                };
                ClusterBridgeCommand::ScaleWorkload {
                    cluster_id,
                    namespace: scale.namespace.clone(),
                    kind: scale.kind.clone(),
                    name: scale.name.clone(),
                    replicas,
                }
            }
            WorkloadActionDialogState::Confirm(confirm) => {
                if !confirm.can_submit() {
                    return;
                }
                let spec = &confirm.dialog.spec;
                match confirm.action {
                    WorkloadActionKind::Restart => ClusterBridgeCommand::RestartWorkload {
                        cluster_id,
                        namespace: spec.namespace.clone(),
                        kind: spec.kind.clone(),
                        name: spec.name.clone(),
                    },
                    WorkloadActionKind::RestartPod => ClusterBridgeCommand::RestartPod {
                        cluster_id,
                        namespace: spec.namespace.clone(),
                        name: spec.name.clone(),
                    },
                    WorkloadActionKind::Delete => ClusterBridgeCommand::DeleteResource {
                        cluster_id,
                        namespace: (!spec.namespace.trim().is_empty())
                            .then(|| spec.namespace.clone()),
                        kind: spec.kind.clone(),
                        name: spec.name.clone(),
                    },
                    _ => return,
                }
            }
        };
        self.workload_action_modal.set_submitting(true);
        self.dispatch_command(cmd);
        cx.notify();
    }

    fn schedule_toast_dismiss(&self, toast_id: u64, kind: ActionToastKind, cx: &mut Context<Self>) {
        let secs = match kind {
            ActionToastKind::Success => 4,
            ActionToastKind::Error => 7,
        };
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(secs))
                .await;
            let _ = this.update(cx, |shell, cx| {
                if shell.action_toast.dismiss_if_id(toast_id) {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn render_workload_action_modal_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.workload_action_modal.is_open() {
            return None;
        }
        let theme = OrbitTheme::get(cx).clone();
        let entity = cx.entity().clone();
        let callbacks = WorkloadActionModalCallbacks {
            on_close: {
                let e = entity.clone();
                std::rc::Rc::new(move |_, cx| {
                    e.update(cx, |shell, cx| {
                        let is_submitting = match &shell.workload_action_modal.dialog {
                            WorkloadActionDialogState::Scale(s) => s.submitting,
                            WorkloadActionDialogState::Confirm(c) => c.dialog.submitting,
                            WorkloadActionDialogState::Closed => false,
                        };
                        if !is_submitting {
                            shell.workload_action_modal.close();
                            cx.notify();
                        }
                    });
                })
            },
            on_submit: {
                let e = entity.clone();
                std::rc::Rc::new(move |_, cx| {
                    e.update(cx, |shell, cx| {
                        shell.submit_workload_action_modal(cx);
                    });
                })
            },
            on_decrement: {
                let e = entity.clone();
                std::rc::Rc::new(move |_, cx| {
                    e.update(cx, |shell, cx| {
                        if let WorkloadActionDialogState::Scale(scale) =
                            &mut shell.workload_action_modal.dialog
                        {
                            scale.decrement();
                            cx.notify();
                        }
                    });
                })
            },
            on_increment: {
                let e = entity.clone();
                std::rc::Rc::new(move |_, cx| {
                    e.update(cx, |shell, cx| {
                        if let WorkloadActionDialogState::Scale(scale) =
                            &mut shell.workload_action_modal.dialog
                        {
                            scale.increment();
                            cx.notify();
                        }
                    });
                })
            },
        };
        render_workload_action_modal(&self.workload_action_modal, &theme, &callbacks)
    }

    fn subscribe_port_forward_input(
        input: &gpui::Entity<gpui::component::input::InputState>,
        field: PortForwardModalField,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Subscription {
        use gpui::component::input::InputEvent;

        cx.subscribe_in(
            input,
            window,
            move |shell, input, event: &InputEvent, _window, cx| match event {
                InputEvent::Change => {
                    if let Some(m) = shell.port_forward_modal.as_mut() {
                        let value = input.read(cx).value().to_string();
                        match field {
                            PortForwardModalField::LocalPort => m.local_port_input = value,
                            PortForwardModalField::RemotePort => m.remote_port_input = value,
                            PortForwardModalField::ResourceName => {}
                        }
                        m.error = None;
                        cx.notify();
                    }
                }
                InputEvent::Focus => {
                    if let Some(m) = shell.port_forward_modal.as_mut() {
                        m.active_field = field;
                        cx.notify();
                    }
                }
                InputEvent::PressEnter { .. } => {
                    shell.submit_port_forward_modal(cx);
                }
                InputEvent::Blur => {}
            },
        )
    }

    fn init_port_forward_inputs(
        &mut self,
        modal: &PortForwardModalState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let inputs = PortForwardInputs::new(
            &modal.local_port_input,
            &modal.remote_port_input,
            window,
            cx,
        );
        let local_sub = Self::subscribe_port_forward_input(
            &inputs.local,
            PortForwardModalField::LocalPort,
            window,
            cx,
        );
        let remote_sub = Self::subscribe_port_forward_input(
            &inputs.remote,
            PortForwardModalField::RemotePort,
            window,
            cx,
        );
        inputs.focus_field(modal.active_field, window, cx);
        self.port_forward_inputs = Some(inputs);
        self.port_forward_subscriptions = vec![local_sub, remote_sub];
    }

    fn focus_port_forward_field(
        &self,
        field: PortForwardModalField,
        window: &mut Window,
        cx: &mut App,
    ) {
        if field == PortForwardModalField::ResourceName {
            self.focus_handle.focus(window, cx);
        } else if let Some(inputs) = &self.port_forward_inputs {
            inputs.focus_field(field, window, cx);
        }
    }

    fn close_port_forward_modal(&mut self) {
        self.port_forward_modal = None;
        self.port_forward_inputs = None;
        self.port_forward_subscriptions.clear();
    }

    fn sync_port_forward_inputs(&self, window: &mut Window, cx: &mut App) {
        if let (Some(modal), Some(inputs)) = (&self.port_forward_modal, &self.port_forward_inputs) {
            inputs.sync_from_state(modal, window, cx);
        }
    }

    fn open_port_forward_target_modal(
        &mut self,
        namespace: &str,
        kind: &str,
        name: &str,
        detected_ports: Vec<u16>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ClusterConnectionState::Connected { cluster_id, .. } = &self.state.connection_state
        else {
            return;
        };
        let cluster_id = cluster_id.clone();
        let cluster_name = self.state.cluster_display_name(&cluster_id);
        let active_local_ports: Vec<u16> = self
            .resources
            .port_forwards
            .port_forwards
            .iter()
            .map(|pf| pf.local_port)
            .collect();
        self.state.close_dropdown();
        self.resources.namespaces.close_dropdown();
        self.context_menu.close();
        let modal = PortForwardModalState::new_targeted(
            cluster_id,
            cluster_name,
            namespace,
            kind,
            name,
            detected_ports,
            active_local_ports,
        );
        self.init_port_forward_inputs(&modal, window, cx);
        self.port_forward_modal = Some(modal);
        cx.notify();
    }

    fn open_port_forward_create_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ClusterConnectionState::Connected { cluster_id, .. } = &self.state.connection_state
        else {
            return;
        };
        let cluster_id = cluster_id.clone();
        let cluster_name = self.state.cluster_display_name(&cluster_id);
        if self
            .resources
            .namespaces
            .needs_load_for_cluster(&cluster_id)
        {
            let cmd = self
                .resources
                .namespaces
                .begin_load_for_cluster(&cluster_id);
            self.dispatch_command(cmd);
        }
        if self.resources.services.needs_load_for_cluster(&cluster_id) {
            let cmd = self.resources.services.begin_load_for_cluster(&cluster_id);
            self.dispatch_command(cmd);
        }
        if self.resources.pods.needs_load_for_cluster(&cluster_id) {
            let cmd = self.resources.pods.begin_load_for_cluster(&cluster_id);
            self.dispatch_command(cmd);
        }
        if self
            .resources
            .deployments
            .needs_load_for_cluster(&cluster_id)
        {
            let cmd = self
                .resources
                .deployments
                .begin_load_for_cluster(&cluster_id);
            self.dispatch_command(cmd);
        }
        if self
            .resources
            .statefulsets
            .needs_load_for_cluster(&cluster_id)
        {
            let cmd = self
                .resources
                .statefulsets
                .begin_load_for_cluster(&cluster_id);
            self.dispatch_command(cmd);
        }
        if self
            .resources
            .replicasets
            .needs_load_for_cluster(&cluster_id)
        {
            let cmd = self
                .resources
                .replicasets
                .begin_load_for_cluster(&cluster_id);
            self.dispatch_command(cmd);
        }

        let available_namespaces: Vec<String> = self
            .resources
            .namespaces
            .namespaces
            .iter()
            .map(|ns| ns.name.clone())
            .collect();
        let mut resources = Vec::new();
        for svc in &self.resources.services.services {
            resources.push(PortForwardResourceOption {
                namespace: svc.namespace.clone(),
                kind: "Service".to_string(),
                name: svc.name.clone(),
                ports: extract_ports_from_service(svc),
            });
        }
        for pod in &self.resources.pods.pods {
            resources.push(PortForwardResourceOption {
                namespace: pod.namespace.clone(),
                kind: "Pod".to_string(),
                name: pod.name.clone(),
                ports: extract_ports_from_pod(pod),
            });
        }
        for dep in &self.resources.deployments.deployments {
            resources.push(PortForwardResourceOption {
                namespace: dep.namespace.clone(),
                kind: "Deployment".to_string(),
                name: dep.name.clone(),
                ports: extract_ports_from_deployment(dep),
            });
        }
        for ss in &self.resources.statefulsets.statefulsets {
            resources.push(PortForwardResourceOption {
                namespace: ss.namespace.clone(),
                kind: "StatefulSet".to_string(),
                name: ss.name.clone(),
                ports: extract_ports_from_statefulset(ss),
            });
        }
        for rs in &self.resources.replicasets.replicasets {
            resources.push(PortForwardResourceOption {
                namespace: rs.namespace.clone(),
                kind: "ReplicaSet".to_string(),
                name: rs.name.clone(),
                ports: extract_ports_from_replicaset(rs),
            });
        }
        let active_local_ports: Vec<u16> = self
            .resources
            .port_forwards
            .port_forwards
            .iter()
            .map(|pf| pf.local_port)
            .collect();

        self.state.close_dropdown();
        self.resources.namespaces.close_dropdown();
        self.context_menu.close();
        let modal = PortForwardModalState::new_create(
            cluster_id,
            cluster_name,
            available_namespaces,
            resources,
            active_local_ports,
        );
        self.init_port_forward_inputs(&modal, window, cx);
        self.port_forward_modal = Some(modal);
        cx.notify();
    }

    fn submit_port_forward_modal(&mut self, cx: &mut Context<Self>) {
        let Some(modal) = self.port_forward_modal.as_mut() else {
            return;
        };
        if !modal.can_submit() {
            return;
        }
        let Some(local_port) = modal.parsed_local_port() else {
            return;
        };
        let Some(remote_port) = modal.parsed_remote_port() else {
            return;
        };
        modal.submitting = true;
        modal.error = None;
        let cmd = ClusterBridgeCommand::StartPortForward {
            cluster_id: modal.cluster_id.clone(),
            namespace: modal.namespace.trim().to_string(),
            kind: modal.kind.clone(),
            name: modal.name.trim().to_string(),
            local_port,
            remote_port,
        };
        self.dispatch_command(cmd);
        cx.notify();
    }

    fn open_port_forward_in_browser(&mut self, local_port: u16, cx: &mut App) {
        let url = views::port_forward::format_port_forward_url(local_port);
        cx.open_url(&url);
    }

    fn copy_port_forward_url(&mut self, local_port: u16, cx: &mut Context<Self>) {
        let url = views::port_forward::format_port_forward_url(local_port);
        cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
        let toast_id = self
            .action_toast
            .show_success("Copied URL", format!("Copied {url} to clipboard"));
        self.schedule_toast_dismiss(toast_id, ActionToastKind::Success, cx);
        cx.notify();
    }

    pub(crate) fn copy_images_to_clipboard(&mut self, images: &[String], cx: &mut Context<Self>) {
        let Some(text) = views::format_images_for_clipboard(images) else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
        let toast_id = self
            .action_toast
            .show_success("Copied Image", format!("Copied {text} to clipboard"));
        self.schedule_toast_dismiss(toast_id, ActionToastKind::Success, cx);
        cx.notify();
    }

    fn stop_port_forward(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(cluster_id) = self.state.active_cluster_id.clone() else {
            return;
        };
        self.resources.port_forwards.mark_stopping(&id);
        self.dispatch_command(ClusterBridgeCommand::StopPortForward { cluster_id, id });
        cx.notify();
    }

    fn stop_selected_port_forwards(&mut self, cx: &mut Context<Self>) {
        let Some(cluster_id) = self.state.active_cluster_id.clone() else {
            return;
        };
        let ids: Vec<String> = self
            .resources
            .port_forwards
            .selected_ids
            .iter()
            .cloned()
            .collect();
        if ids.is_empty() {
            return;
        }
        for id in &ids {
            self.resources.port_forwards.mark_stopping(id);
        }
        self.dispatch_command(ClusterBridgeCommand::StopSelectedPortForwards { cluster_id, ids });
        cx.notify();
    }

    fn stop_all_port_forwards(&mut self, cx: &mut Context<Self>) {
        let Some(cluster_id) = self.state.active_cluster_id.clone() else {
            return;
        };
        let ids: Vec<String> = self
            .resources
            .port_forwards
            .port_forwards
            .iter()
            .map(|pf| pf.id.clone())
            .collect();
        for id in ids {
            self.resources.port_forwards.mark_stopping(&id);
        }
        self.dispatch_command(ClusterBridgeCommand::StopAllPortForwards { cluster_id });
        cx.notify();
    }

    fn render_port_forward_modal_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let modal = self.port_forward_modal.as_ref()?;
        let inputs = self.port_forward_inputs.as_ref()?;
        let theme = OrbitTheme::get(cx).clone();
        let close_entity = cx.entity().clone();
        let submit_entity = cx.entity().clone();
        let focus_entity = cx.entity().clone();
        let port_entity = cx.entity().clone();
        let kind_entity = cx.entity().clone();
        let ns_entity = cx.entity().clone();
        let res_entity = cx.entity().clone();

        let callbacks = PortForwardModalCallbacks {
            on_close: std::rc::Rc::new(move |window, cx| {
                close_entity.update(cx, |shell, cx| {
                    if !shell
                        .port_forward_modal
                        .as_ref()
                        .is_some_and(|m| m.submitting)
                    {
                        shell.close_port_forward_modal();
                        shell.focus_handle.focus(window, cx);
                        cx.notify();
                    }
                });
            }),
            on_submit: std::rc::Rc::new(move |_, cx| {
                submit_entity.update(cx, |shell, cx| {
                    shell.submit_port_forward_modal(cx);
                });
            }),
            on_focus_field: std::rc::Rc::new(move |field, window, cx| {
                focus_entity.update(cx, |shell, cx| {
                    if let Some(m) = shell.port_forward_modal.as_mut() {
                        m.active_field = field;
                        shell.focus_port_forward_field(field, window, cx);
                        cx.notify();
                    }
                });
            }),
            on_select_detected_port: std::rc::Rc::new(move |port, window, cx| {
                port_entity.update(cx, |shell, cx| {
                    if let Some(m) = shell.port_forward_modal.as_mut() {
                        m.select_detected_port(port);
                        shell.sync_port_forward_inputs(window, cx);
                        cx.notify();
                    }
                });
            }),
            on_select_kind: std::rc::Rc::new(move |kind, window, cx| {
                kind_entity.update(cx, |shell, cx| {
                    if let Some(m) = shell.port_forward_modal.as_mut() {
                        m.set_kind(&kind);
                        shell.sync_port_forward_inputs(window, cx);
                        cx.notify();
                    }
                });
            }),
            on_select_namespace: std::rc::Rc::new(move |ns, window, cx| {
                ns_entity.update(cx, |shell, cx| {
                    if let Some(m) = shell.port_forward_modal.as_mut() {
                        m.set_namespace(&ns);
                        shell.sync_port_forward_inputs(window, cx);
                        cx.notify();
                    }
                });
            }),
            on_select_resource: std::rc::Rc::new(move |name, window, cx| {
                res_entity.update(cx, |shell, cx| {
                    if let Some(m) = shell.port_forward_modal.as_mut() {
                        m.select_resource(&name);
                        shell.sync_port_forward_inputs(window, cx);
                        cx.notify();
                    }
                });
            }),
        };

        Some(render_port_forward_modal(modal, inputs, &theme, &callbacks))
    }

    fn render_action_toast_overlay_view(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.action_toast.current()?;
        let theme = OrbitTheme::get(cx).clone();
        let entity = cx.entity().clone();
        render_action_toast_overlay(
            &self.action_toast,
            &theme,
            std::rc::Rc::new(move |_, cx| {
                entity.update(cx, |shell, cx| {
                    shell.action_toast.dismiss();
                    cx.notify();
                });
            }),
        )
    }

    fn open_context_menu(
        &mut self,
        anchor: Point<Pixels>,
        entries: Vec<ContextMenuEntry>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.state.close_dropdown();
        self.resources.namespaces.close_dropdown();
        self.settings_dropdown.close();
        let previous_focus = window.focused(cx).or_else(|| Some(self.focus_handle.clone()));
        let menu = build_popup_menu(&entries, previous_focus.clone(), window, cx);
        let menu_focus = menu.focus_handle(cx);
        let subscription =
            cx.subscribe_in(&menu, window, |shell, _, _: &DismissEvent, window, cx| {
                shell.dismiss_context_menu_and_restore_focus(window, cx);
                cx.notify();
            });
        menu_focus.focus(window, cx);
        self.context_menu
            .open_with_menu(anchor, menu, previous_focus, subscription);
        cx.notify();
    }

    fn dismiss_context_menu(&mut self) {
        self.context_menu.close();
    }

    fn dismiss_context_menu_and_restore_focus(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.context_menu.close_and_restore_focus(window, cx);
    }

    fn active_namespaced_view(&self) -> Option<WorkspaceView> {
        self.tabs
            .active_view()
            .filter(|view| view.supports_namespace_filter())
    }

    fn reset_page_for_view(&mut self, view: WorkspaceView) {
        if let Some((_, table)) = self.table_mut_for_view(view) {
            table.reset_page();
        }
    }

    fn apply_namespace_selection_change(
        &mut self,
        view: WorkspaceView,
        updated: Option<Vec<String>>,
        cx: &mut Context<Self>,
    ) {
        if let Some(namespaces) = updated
            && let Some(cluster_id) = self.resources.namespaces.cluster_id.clone()
        {
            self.dispatch_command(ClusterBridgeCommand::SaveNamespaceSelection {
                cluster_id,
                view_id: view.id().to_string(),
                namespaces,
            });
        }
        self.reset_page_for_view(view);
        cx.notify();
    }

    fn filter_by_namespace(&mut self, ns: &str, cx: &mut Context<Self>) {
        if ns.is_empty() {
            return;
        }
        let Some(view) = self.active_namespaced_view() else {
            return;
        };
        let updated = self
            .resources
            .namespaces
            .set_single_namespace_for_view(view, ns);
        self.apply_namespace_selection_change(view, updated, cx);
    }

    fn hydrate_exemplar_tables(&mut self) {
        let cluster_id = self.state.active_cluster_id.as_deref();
        self.resources.pods.hydrate_table_preferences(
            cluster_id,
            &self.table_preferences,
            &views::pods::pod_columns(),
        );
        self.resources.deployments.hydrate_table_preferences(
            cluster_id,
            &self.table_preferences,
            &views::deployments::deployment_columns(),
        );
        self.resources.daemonsets.hydrate_table_preferences(
            cluster_id,
            &self.table_preferences,
            &views::daemonsets::daemonset_columns(),
        );
        self.resources.statefulsets.hydrate_table_preferences(
            cluster_id,
            &self.table_preferences,
            &views::statefulsets::statefulset_columns(),
        );
        self.resources.replicasets.hydrate_table_preferences(
            cluster_id,
            &self.table_preferences,
            &views::replicasets::replicaset_columns(),
        );
        self.resources.jobs.hydrate_table_preferences(
            cluster_id,
            &self.table_preferences,
            &views::jobs::job_columns(),
        );
        self.resources.cronjobs.hydrate_table_preferences(
            cluster_id,
            &self.table_preferences,
            &views::cronjobs::cronjob_columns(),
        );
        self.resources.list_views.hpas.hydrate_table_preferences(
            cluster_id,
            &self.table_preferences,
            &views::hpas::hpa_columns(),
        );
        self.resources.nodes.hydrate_table_preferences(
            cluster_id,
            &self.table_preferences,
            &views::nodes::node_columns(),
        );
        self.resources.services.hydrate_table_preferences(
            cluster_id,
            &self.table_preferences,
            &views::services::service_columns(),
        );
        self.resources.events.hydrate_table_preferences(
            cluster_id,
            &self.table_preferences,
            &views::events::event_columns(),
        );
    }

    fn exemplar_table_mut(
        &mut self,
        view: WorkspaceView,
    ) -> Option<(
        &'static str,
        &mut crate::components::DataTableState,
        Vec<crate::components::TableColumn>,
    )> {
        match view {
            WorkspaceView::Pods => Some((
                "pods",
                &mut self.resources.pods.table,
                views::pods::pod_columns(),
            )),
            WorkspaceView::Deployments => Some((
                "deployments",
                &mut self.resources.deployments.table,
                views::deployments::deployment_columns(),
            )),
            WorkspaceView::DaemonSets => Some((
                "daemonsets",
                &mut self.resources.daemonsets.table,
                views::daemonsets::daemonset_columns(),
            )),
            WorkspaceView::StatefulSets => Some((
                "statefulsets",
                &mut self.resources.statefulsets.table,
                views::statefulsets::statefulset_columns(),
            )),
            WorkspaceView::ReplicaSets => Some((
                "replicasets",
                &mut self.resources.replicasets.table,
                views::replicasets::replicaset_columns(),
            )),
            WorkspaceView::Jobs => Some((
                "jobs",
                &mut self.resources.jobs.table,
                views::jobs::job_columns(),
            )),
            WorkspaceView::CronJobs => Some((
                "cronjobs",
                &mut self.resources.cronjobs.table,
                views::cronjobs::cronjob_columns(),
            )),
            WorkspaceView::Hpas => Some((
                "hpas",
                &mut self.resources.list_views.hpas.table,
                views::hpas::hpa_columns(),
            )),
            WorkspaceView::Nodes => Some((
                "nodes",
                &mut self.resources.nodes.table,
                views::nodes::node_columns(),
            )),
            WorkspaceView::Services => Some((
                "services",
                &mut self.resources.services.table,
                views::services::service_columns(),
            )),
            WorkspaceView::Events => Some((
                "events",
                &mut self.resources.events.table,
                views::events::event_columns(),
            )),
            _ => None,
        }
    }

    fn persist_table_config(
        &mut self,
        table_id: &str,
        config: orbit_core::config::PersistedTableConfig,
    ) {
        self.table_preferences
            .tables
            .insert(table_id.to_string(), config.clone());
        self.dispatch_command(ClusterBridgeCommand::SaveTableConfig {
            table_id: table_id.to_string(),
            config,
        });
    }

    fn persist_cluster_table_filters(
        &mut self,
        table_id: &str,
        filters: orbit_core::config::PersistedClusterTableFilters,
    ) {
        let Some(cluster_id) = self.state.active_cluster_id.clone() else {
            return;
        };
        self.table_preferences
            .clusters
            .entry(cluster_id.clone())
            .or_default()
            .insert(table_id.to_string(), filters.clone());
        self.dispatch_command(ClusterBridgeCommand::SaveClusterTableFilters {
            cluster_id,
            table_id: table_id.to_string(),
            filters,
        });
    }

    fn handle_exemplar_table_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        if event.keystroke.modifiers.control
            || event.keystroke.modifiers.alt
            || event.keystroke.modifiers.platform
        {
            return false;
        }
        let active_view = self.sidebar.active_view;
        let key_lower = event.keystroke.key.to_ascii_lowercase();
        let Some((table_id, table, _)) = self.exemplar_table_mut(active_view) else {
            return false;
        };

        if key_lower == "escape" && table.config_popover_open {
            table.config_popover_open = false;
            cx.notify();
            return true;
        }
        if !table.filters.search_focused {
            return false;
        }

        let mut changed = false;
        if key_lower == "escape" {
            table.filters.search_focused = false;
            cx.notify();
            return true;
        } else if key_lower == "backspace" {
            if table.filters.search_query.pop().is_some() {
                table.reset_page();
                changed = true;
            }
        } else if let Some(ch) = event.keystroke.key_char.as_deref()
            && !ch.is_empty()
            && !ch.chars().any(char::is_control)
        {
            table.filters.search_query.push_str(ch);
            table.reset_page();
            changed = true;
        } else if key_lower == "space" {
            table.filters.search_query.push(' ');
            table.reset_page();
            changed = true;
        }

        if changed {
            let filters = table.to_persisted_filters();
            self.persist_cluster_table_filters(table_id, filters);
        }
        cx.notify();
        true
    }

    fn table_action_cb(
        &self,
        view: WorkspaceView,
        cx: &mut Context<Self>,
        f: impl 'static
        + Fn(
            &mut Self,
            &'static str,
            &mut crate::components::DataTableState,
            &[crate::components::TableColumn],
        ),
    ) -> crate::components::TableActionCallback {
        let entity = cx.entity().clone();
        std::rc::Rc::new(move |_window, cx| {
            entity.update(cx, |shell, cx| {
                if let Some((table_id, mut table, cols)) = shell
                    .exemplar_table_mut(view)
                    .map(|(id, t, c)| (id, t.clone(), c))
                {
                    f(shell, table_id, &mut table, &cols);
                    if let Some((_, dst, _)) = shell.exemplar_table_mut(view) {
                        *dst = table;
                    }
                    cx.notify();
                }
            });
        })
    }

    fn table_enhancement_callbacks(
        &self,
        view: WorkspaceView,
        cx: &mut Context<Self>,
    ) -> crate::components::DataTableEnhancementCallbacks {
        use std::rc::Rc;

        let page_entity = cx.entity().clone();
        let on_page_change: crate::components::PageChangeCallback =
            Rc::new(move |first, page_size, _window, cx| {
                page_entity.update(cx, |shell, cx| {
                    if let Some((table_id, table, _)) = shell.exemplar_table_mut(view) {
                        let size_changed = table.pagination.page_size != page_size;
                        table.pagination.first = first;
                        table.pagination.page_size = page_size;
                        if size_changed {
                            let cfg = table.to_persisted_config();
                            shell.persist_table_config(table_id, cfg);
                        }
                        cx.notify();
                    }
                });
            });

        let focus_entity = cx.entity().clone();
        let on_focus_search: crate::components::TableBoolCallback =
            Rc::new(move |focused, window, cx| {
                focus_entity.update(cx, |shell, cx| {
                    if let Some((_, table, _)) = shell.exemplar_table_mut(view) {
                        table.filters.search_focused = focused;
                        table.config_popover_open = false;
                        if focused {
                            shell.focus_handle.focus(window, cx);
                        }
                        cx.notify();
                    }
                });
            });

        let extra_entity = cx.entity().clone();
        let on_extra_filter: crate::components::TableExtraFilterCallback =
            Rc::new(move |key, value, _window, cx| {
                extra_entity.update(cx, |shell, cx| {
                    if let Some((table_id, table, _)) = shell.exemplar_table_mut(view) {
                        table.set_extra_filter(key, value);
                        let filters = table.to_persisted_filters();
                        shell.persist_cluster_table_filters(table_id, filters);
                        cx.notify();
                    }
                });
            });

        let toggle_col_entity = cx.entity().clone();
        let on_toggle_column: crate::components::TableColumnToggleCallback =
            Rc::new(move |col_id, locked, _window, cx| {
                toggle_col_entity.update(cx, |shell, cx| {
                    if let Some((table_id, table, _)) = shell.exemplar_table_mut(view)
                        && table.toggle_column(&col_id, locked)
                    {
                        let cfg = table.to_persisted_config();
                        shell.persist_table_config(table_id, cfg);
                        cx.notify();
                    }
                });
            });

        let toggle_all_entity = cx.entity().clone();
        let on_toggle_all: crate::components::TableBoolCallback =
            Rc::new(move |visible, _window, cx| {
                toggle_all_entity.update(cx, |shell, cx| {
                    if let Some((table_id, table, cols)) = shell.exemplar_table_mut(view) {
                        table.set_all_columns_visible(&cols, visible);
                        let cfg = table.to_persisted_config();
                        shell.persist_table_config(table_id, cfg);
                        cx.notify();
                    }
                });
            });

        crate::components::DataTableEnhancementCallbacks {
            on_page_change,
            toolbar: crate::components::TableToolbarCallbacks {
                on_focus_search,
                on_clear_search: self.table_action_cb(view, cx, |shell, table_id, table, _| {
                    table.set_search_query("");
                    shell.persist_cluster_table_filters(table_id, table.to_persisted_filters());
                }),
                on_extra_filter,
                on_clear_filters: self.table_action_cb(view, cx, |shell, table_id, table, _| {
                    table.clear_filters();
                    shell.persist_cluster_table_filters(table_id, table.to_persisted_filters());
                }),
                on_toggle_columns_popover: self.table_action_cb(view, cx, |_, _, table, _| {
                    table.config_popover_open = !table.config_popover_open;
                    table.filters.search_focused = false;
                }),
            },
            column_config: crate::components::ColumnConfigCallbacks {
                on_close: self.table_action_cb(view, cx, |_, _, table, _| {
                    table.config_popover_open = false;
                }),
                on_toggle_column,
                on_toggle_all,
                on_reset_defaults: self.table_action_cb(
                    view,
                    cx,
                    |shell, table_id, table, cols| {
                        table.reset_columns(cols);
                        shell.persist_table_config(table_id, table.to_persisted_config());
                    },
                ),
            },
        }
    }

    fn table_mut_for_view(
        &mut self,
        view: WorkspaceView,
    ) -> Option<(&'static str, &mut crate::components::DataTableState)> {
        match view {
            WorkspaceView::Nodes => Some(("nodes", &mut self.resources.nodes.table)),
            WorkspaceView::Namespaces => {
                Some(("namespaces", &mut self.resources.namespaces_view.table))
            }
            WorkspaceView::Events => Some(("events", &mut self.resources.events.table)),
            WorkspaceView::Pods => Some(("pods", &mut self.resources.pods.table)),
            WorkspaceView::Deployments => {
                Some(("deployments", &mut self.resources.deployments.table))
            }
            WorkspaceView::StatefulSets => {
                Some(("statefulsets", &mut self.resources.statefulsets.table))
            }
            WorkspaceView::DaemonSets => {
                Some(("daemonsets", &mut self.resources.daemonsets.table))
            }
            WorkspaceView::ReplicaSets => {
                Some(("replicasets", &mut self.resources.replicasets.table))
            }
            WorkspaceView::Jobs => Some(("jobs", &mut self.resources.jobs.table)),
            WorkspaceView::CronJobs => Some(("cronjobs", &mut self.resources.cronjobs.table)),
            WorkspaceView::Hpas => Some(("hpas", &mut self.resources.list_views.hpas.table)),
            WorkspaceView::Services => Some(("services", &mut self.resources.services.table)),
            WorkspaceView::Ingresses => Some(("ingresses", &mut self.resources.ingresses.table)),
            WorkspaceView::PortForward => {
                Some(("port_forwards", &mut self.resources.port_forwards.table))
            }
            WorkspaceView::PersistentVolumes => Some((
                "persistent_volumes",
                &mut self.resources.persistent_volumes.table,
            )),
            WorkspaceView::PersistentVolumeClaims => Some((
                "persistent_volume_claims",
                &mut self.resources.persistent_volume_claims.table,
            )),
            WorkspaceView::StorageClasses => Some((
                "storage_classes",
                &mut self.resources.list_views.storage_classes.table,
            )),
            WorkspaceView::ConfigMaps => {
                Some(("configmaps", &mut self.resources.configmaps.table))
            }
            WorkspaceView::Secrets => Some(("secrets", &mut self.resources.secrets.table)),
            WorkspaceView::SecurityOverview => {
                Some(("security_overview", &mut self.resources.list_views.security_overview.table))
            }
            WorkspaceView::NetworkPolicies => Some((
                "network_policies",
                &mut self.resources.network_policies.table,
            )),
            WorkspaceView::PodSecurity => {
                Some(("pod_security", &mut self.resources.pod_security.table))
            }
            WorkspaceView::ResourceQuotas => {
                Some(("resource_quotas", &mut self.resources.resource_quotas.table))
            }
            WorkspaceView::AdmissionWebhooks => Some((
                "admission_webhooks",
                &mut self.resources.list_views.admission_webhooks.table,
            )),
            WorkspaceView::Overview
            | WorkspaceView::WorkloadsOverview
            | WorkspaceView::StorageOverview
            | WorkspaceView::Settings => None,
        }
    }

    fn ensure_kit_table_for_view(
        &mut self,
        view: WorkspaceView,
        theme: &OrbitTheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let container_width =
            table_container_width(f32::from(window.viewport_size().width), &self.sidebar);
        let view_columns = self.exemplar_table_mut(view).map(|(_, _, cols)| cols);
        let Some((table_id, table)) = self.table_mut_for_view(view) else {
            return;
        };
        if table.kit_table.is_some() {
            return;
        }
        if let Some(cols) = view_columns.as_deref() {
            table.clamp_column_widths_for_viewport(cols, container_width);
        }

        let delegate = crate::components::data_table::OrbitTableDelegate::new(
            Vec::new(),
            0,
            0,
            std::rc::Rc::new(|_| String::new()),
            std::rc::Rc::new(|_, _, _| div().into_any_element()),
            table,
            theme.clone(),
        );
        let entity = cx.new(|cx| {
            gpui::component::table::TableState::new(delegate, window, cx)
                .col_movable(false)
                .col_selectable(false)
        });
        let shell_for_row = cx.entity().clone();
        let default_on_toggle_row: crate::components::RowSelectToggleCallback =
            std::rc::Rc::new(move |_abs_row_ix, row_key, checked, _window, cx| {
                shell_for_row.update(cx, |shell, cx| {
                    if let Some((_, table)) = shell.table_mut_for_view(view) {
                        table.set_row_checked(row_key.to_string(), checked);
                        cx.notify();
                    }
                });
            });
        let shell_for_all = cx.entity().clone();
        let table_weak = entity.downgrade();
        let default_on_toggle_all: crate::components::SelectAllToggleCallback =
            std::rc::Rc::new(move |select_all, _window, cx| {
                let visible_keys: Vec<String> = table_weak
                    .upgrade()
                    .map(|t| t.read(cx).delegate().visible_row_keys())
                    .unwrap_or_default();
                shell_for_all.update(cx, |shell, cx| {
                    if let Some((_, table)) = shell.table_mut_for_view(view) {
                        table.set_all_rows_checked(&visible_keys, select_all);
                        cx.notify();
                    }
                });
            });
        entity.update(cx, |table_state, _| {
            table_state
                .delegate_mut()
                .set_default_selection_callbacks(default_on_toggle_row, default_on_toggle_all);
        });
        table.kit_table = Some(entity.clone());

        let sub = cx.subscribe_in(
            &entity,
            window,
            move |shell, table_entity, event, window, cx| {
                use gpui::component::table::TableEvent;
                match event {
                    TableEvent::ColumnWidthsChanged(widths) => {
                        let columns = table_entity.read(cx).delegate().columns.clone();
                        let updated_cfg = shell
                            .table_mut_for_view(view)
                            .and_then(|(id, table)| {
                                if table.apply_kit_column_widths(&columns, widths) {
                                    Some((id, table.to_persisted_config()))
                                } else {
                                    None
                                }
                            });
                        if let Some((id, cfg)) = updated_cfg {
                            shell.persist_table_config(id, cfg);
                            cx.notify();
                        }
                    }
                    TableEvent::SelectRow(local_ix) | TableEvent::DoubleClickedRow(local_ix) => {
                        let (row_info, on_row_click) = {
                            let state = table_entity.read(cx);
                            let delegate = state.delegate();
                            (
                                delegate.row_key_at(*local_ix),
                                delegate.on_row_click.clone(),
                            )
                        };
                        if let Some((abs_row_ix, row_key)) = row_info {
                            if let Some((_, table)) = shell.table_mut_for_view(view) {
                                table.selected_row_key = Some(row_key.to_string());
                            }
                            if let Some(cb) = on_row_click {
                                window.defer(cx, move |window, cx| {
                                    let click_event = gpui::ClickEvent::Keyboard(
                                        gpui::KeyboardClickEvent::default(),
                                    );
                                    (cb)(abs_row_ix, row_key, &click_event, window, cx);
                                });
                            } else {
                                cx.notify();
                            }
                        }
                    }
                    TableEvent::RightClickedRow(Some(local_ix)) => {
                        let (row_info, on_row_context_menu) = {
                            let state = table_entity.read(cx);
                            let delegate = state.delegate();
                            (
                                delegate.row_key_at(*local_ix),
                                delegate.on_row_context_menu.clone(),
                            )
                        };
                        if let (Some((abs_row_ix, row_key)), Some(cb)) =
                            (row_info, on_row_context_menu)
                        {
                            let position = window.mouse_position();
                            window.defer(cx, move |window, cx| {
                                let mouse_event = gpui::MouseDownEvent {
                                    position,
                                    button: gpui::MouseButton::Right,
                                    ..Default::default()
                                };
                                (cb)(abs_row_ix, row_key, &mouse_event, window, cx);
                            });
                        }
                    }
                    TableEvent::ClearSelection => {
                        if let Some((_, table)) = shell.table_mut_for_view(view) {
                            table.clear_selection();
                            cx.notify();
                        }
                    }
                    _ => {}
                }
            },
        );
        self.table_subscriptions.push(sub);
        let _ = table_id;
    }

    fn dispatch_command(&self, cmd: ClusterBridgeCommand) {
        if let Err(err) = self.command_tx.send(cmd) {
            tracing::warn!(error = %err, "Failed to send command to cluster bridge");
        }
    }

    fn select_workspace_view(&mut self, view: WorkspaceView, cx: &mut Context<Self>) {
        self.inline_edit.cancel();
        self.settings_dropdown.close();
        self.resources.namespaces.close_dropdown();
        if view != self.sidebar.active_view {
            self.drawer.reset_for_context_change();
        }
        for cmd in select_workspace_view_with_tabs(
            &self.state,
            &mut self.sidebar,
            &mut self.resources,
            &mut self.tabs,
            view,
        ) {
            self.dispatch_command(cmd);
        }
        cx.notify();
    }

    fn persist_tabs(&self) {
        if let Some(cmd) = self.tabs.persistence_command() {
            self.dispatch_command(cmd);
        }
    }

    fn sync_active_tab_view(&mut self, prev_view: WorkspaceView) {
        self.inline_edit.cancel();
        self.settings_dropdown.close();
        self.resources.namespaces.close_dropdown();
        let active = self.tabs.active_view();
        self.sidebar.sync_for_view(active);
        if self.sidebar.active_view != prev_view {
            self.drawer.reset_for_context_change();
        }
        if let Some(cmd) = load_command_for_active_view(&self.state, &mut self.resources, active) {
            self.dispatch_command(cmd);
        }
        if let Some(sync_cmd) = sync_active_watchers_command(
            &self.state,
            &mut self.resources,
            &self.tabs,
            self.sidebar.active_view,
        ) {
            self.dispatch_command(sync_cmd);
        }
        self.persist_tabs();
    }

    fn activate_tab(&mut self, tab: impl Into<navigation::WorkspaceTab>, cx: &mut Context<Self>) {
        let prev_view = self.sidebar.active_view;
        self.tabs.set_active_tab(tab);
        self.sync_active_tab_view(prev_view);
        cx.notify();
    }

    fn close_tab(&mut self, tab: impl Into<navigation::WorkspaceTab>, cx: &mut Context<Self>) {
        self.request_close_tabs_action(views::edit::PendingCloseTabsAction::CloseSingle(tab.into()), cx);
    }

    fn close_other_tabs(
        &mut self,
        tab: impl Into<navigation::WorkspaceTab>,
        cx: &mut Context<Self>,
    ) {
        self.request_close_tabs_action(views::edit::PendingCloseTabsAction::CloseOthers(tab.into()), cx);
    }

    fn close_tabs_to_right(
        &mut self,
        tab: impl Into<navigation::WorkspaceTab>,
        cx: &mut Context<Self>,
    ) {
        self.request_close_tabs_action(views::edit::PendingCloseTabsAction::CloseRight(tab.into()), cx);
    }

    fn close_all_tabs(&mut self, cx: &mut Context<Self>) {
        self.request_close_tabs_action(views::edit::PendingCloseTabsAction::CloseAll, cx);
    }

    fn request_close_tabs_action(
        &mut self,
        action: views::edit::PendingCloseTabsAction,
        cx: &mut Context<Self>,
    ) {
        let dirty = dirty_edit_tabs_for_close_action(&self.tabs, &self.edit_tabs, &action);
        if !dirty.is_empty() {
            let cluster_name = self
                .active_cluster_id()
                .map(|id| self.state.cluster_display_name(id))
                .unwrap_or_else(|| "Cluster".to_string());
            let dialog = build_unsaved_changes_confirm_dialog(&cluster_name, &dirty);
            self.pending_edit_close = Some((action, dialog));
            cx.notify();
            return;
        }
        self.execute_close_tabs_action(action, cx);
    }

    fn confirm_pending_edit_close(&mut self, cx: &mut Context<Self>) {
        if let Some((action, _)) = self.pending_edit_close.take() {
            self.execute_close_tabs_action(action, cx);
        }
    }

    fn execute_close_tabs_action(
        &mut self,
        action: views::edit::PendingCloseTabsAction,
        cx: &mut Context<Self>,
    ) {
        let prev_view = self.sidebar.active_view;
        let closed = match action {
            views::edit::PendingCloseTabsAction::CloseSingle(tab) => self.tabs.close_tab(tab),
            views::edit::PendingCloseTabsAction::CloseOthers(tab) => {
                self.tabs.close_other_tabs(tab)
            }
            views::edit::PendingCloseTabsAction::CloseRight(tab) => {
                self.tabs.close_tabs_to_right(tab)
            }
            views::edit::PendingCloseTabsAction::CloseAll => self.tabs.close_all_tabs(),
        };
        self.cleanup_closed_log_tabs(closed.logs);
        cleanup_closed_edit_tabs_in_state(&mut self.edit_tabs, closed.edits);
        self.sync_active_tab_view(prev_view);
        cx.notify();
    }

    pub(crate) fn open_edit_tab(
        &mut self,
        kind: &str,
        namespace: Option<&str>,
        name: &str,
        cx: &mut Context<Self>,
    ) {
        let cluster_id = self.active_cluster_id().map(str::to_string);
        if let Some(cmd) = open_edit_tab_in_state(
            &mut self.tabs,
            &mut self.edit_tabs,
            &mut self.next_edit_request_id,
            cluster_id.as_deref(),
            kind,
            namespace,
            name,
        ) {
            self.dispatch_command(cmd);
        }
        cx.notify();
    }

    fn reload_edit_tab(&mut self, target: &EditTabTarget, cx: &mut Context<Self>) {
        let Some(cluster_id) = self.active_cluster_id().map(str::to_string) else {
            return;
        };
        let Some(entry) = self.edit_tabs.get_mut(target) else {
            return;
        };
        let request_id = self.next_edit_request_id;
        self.next_edit_request_id = self.next_edit_request_id.saturating_add(1);
        entry.session.begin_reload(request_id);
        self.dispatch_command(ClusterBridgeCommand::LoadResourceForEdit {
            cluster_id,
            request_id,
            kind: target.kind.clone(),
            namespace: target.namespace.clone(),
            name: target.name.clone(),
        });
        cx.notify();
    }

    fn submit_edit_tab_save(&mut self, target: &EditTabTarget, cx: &mut Context<Self>) {
        let Some(cluster_id) = self.active_cluster_id().map(str::to_string) else {
            return;
        };
        let request_id = self.next_edit_request_id;
        let payload = match self.edit_tabs.get_mut(target) {
            Some(entry) => {
                if !entry.session.is_dirty() {
                    return;
                }
                match entry.session.begin_save(request_id) {
                    Ok(raw_json) => raw_json,
                    Err(_) => {
                        cx.notify();
                        return;
                    }
                }
            }
            None => return,
        };
        self.next_edit_request_id = self.next_edit_request_id.saturating_add(1);
        self.dispatch_command(ClusterBridgeCommand::ApplyResource {
            cluster_id,
            request_id,
            kind: target.kind.clone(),
            namespace: target.namespace.clone(),
            name: target.name.clone(),
            raw_json: payload,
        });
        cx.notify();
    }

    fn ensure_edit_tab_entities(
        &mut self,
        target: &EditTabTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use gpui::component::input::{InputEvent, InputState};

        let Some(entry) = self.edit_tabs.get_mut(target) else {
            return;
        };
        let yaml_snapshot = entry.session.yaml_content.clone();
        let form_revision = entry.session.form_structure_revision;
        let form_specs = entry
            .session
            .form_model
            .as_ref()
            .map(views::edit::collect_form_input_specs)
            .unwrap_or_default();

        if entry.entities.is_none() {
            let mut entities = views::edit::EditTabEntities::new(&yaml_snapshot, window, cx);
            let target_clone = target.clone();
            let suppress = std::rc::Rc::clone(&entities.suppress_events);
            let sub = cx.subscribe_in(
                &entities.yaml_editor,
                window,
                move |shell, editor, event: &InputEvent, _window, cx| {
                    if matches!(event, InputEvent::Change) && !suppress.get() {
                        let next_yaml = editor.read(cx).value().to_string();
                        if let Some(entry) = shell.edit_tabs.get_mut(&target_clone) {
                            if let Some(ent) = entry.entities.as_mut() {
                                ent.synced_editor_yaml = next_yaml.clone();
                            }
                            entry.session.update_yaml_from_editor(next_yaml);
                            cx.notify();
                        }
                    }
                },
            );
            entities.subscriptions.push(sub);
            entry.entities = Some(entities);
        }

        let Some(entities) = entry.entities.as_mut() else {
            return;
        };
        entities.sync_yaml_editor(&yaml_snapshot, window, cx);

        if entities.synced_form_revision != form_revision {
            entities.form_inputs.clear();
            // Keep index 0 subscription (yaml_editor), drop stale form input subscriptions
            entities.subscriptions.truncate(1);
            for (field_id, initial_val, placeholder) in form_specs {
                let input_state = cx.new(|cx| {
                    InputState::new(window, cx)
                        .placeholder(placeholder)
                        .default_value(initial_val)
                });
                let target_clone = target.clone();
                let key_clone = field_id.clone();
                let suppress = std::rc::Rc::clone(&entities.suppress_events);
                let sub = cx.subscribe_in(
                    &input_state,
                    window,
                    move |shell, input, event: &InputEvent, _window, cx| {
                        if matches!(event, InputEvent::Change) && !suppress.get() {
                            let val = input.read(cx).value().to_string();
                            if let Some(entry) = shell.edit_tabs.get_mut(&target_clone) {
                                entry.session.update_form_model(
                                    |model| {
                                        views::edit::apply_input_value_to_form(
                                            model, &key_clone, val,
                                        );
                                    },
                                    false,
                                );
                                cx.notify();
                            }
                        }
                    },
                );
                entities.subscriptions.push(sub);
                entities.form_inputs.insert(field_id, input_state);
            }
            entities.synced_form_revision = form_revision;
        }
    }

    pub(crate) fn render_edit_tab_content(
        &mut self,
        target: &EditTabTarget,
        theme: &OrbitTheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.ensure_edit_tab_entities(target, window, cx);
        let Some(entry) = self.edit_tabs.get(target) else {
            return div().flex_1().into_any_element();
        };

        let entity = cx.entity().clone();
        let target_cancel = target.clone();
        let target_save = target.clone();
        let target_retry = target.clone();
        let target_mode = target.clone();
        let target_subtab = target.clone();
        let target_mutate = target.clone();

        let callbacks = views::edit::EditViewCallbacks {
            on_cancel: {
                let e = entity.clone();
                std::rc::Rc::new(move |_, cx| {
                    let t = target_cancel.clone();
                    e.update(cx, |shell, cx| {
                        shell.close_tab(WorkspaceTab::Edit(t), cx);
                    });
                })
            },
            on_save: {
                let e = entity.clone();
                std::rc::Rc::new(move |_, cx| {
                    let t = target_save.clone();
                    e.update(cx, |shell, cx| {
                        shell.submit_edit_tab_save(&t, cx);
                    });
                })
            },
            on_retry_load: {
                let e = entity.clone();
                std::rc::Rc::new(move |_, cx| {
                    let t = target_retry.clone();
                    e.update(cx, |shell, cx| {
                        shell.reload_edit_tab(&t, cx);
                    });
                })
            },
            on_toggle_yaml_mode: {
                let e = entity.clone();
                std::rc::Rc::new(move |is_yaml, _, cx| {
                    let t = target_mode.clone();
                    let next_mode = if is_yaml {
                        orbit_core::kubernetes::edit_forms::EditMode::Yaml
                    } else {
                        orbit_core::kubernetes::edit_forms::EditMode::Form
                    };
                    e.update(cx, |shell, cx| {
                        if let Some(entry) = shell.edit_tabs.get_mut(&t) {
                            let _ = entry.session.switch_mode(next_mode);
                            cx.notify();
                        }
                    });
                })
            },
            on_select_sub_tab: {
                let e = entity.clone();
                std::rc::Rc::new(move |sub_tab, _, cx| {
                    let t = target_subtab.clone();
                    e.update(cx, |shell, cx| {
                        if let Some(entry) = shell.edit_tabs.get_mut(&t) {
                            entry.session.active_sub_tab = sub_tab;
                            cx.notify();
                        }
                    });
                })
            },
            on_select_container: {
                let e = entity.clone();
                let t = target.clone();
                std::rc::Rc::new(move |container_idx, _, cx| {
                    let t = t.clone();
                    e.update(cx, |shell, cx| {
                        if let Some(entry) = shell.edit_tabs.get_mut(&t) {
                            entry.session.active_container_index = container_idx;
                            cx.notify();
                        }
                    });
                })
            },
            on_mutate_form: {
                let e = entity.clone();
                std::rc::Rc::new(move |mutator, structural, _, cx| {
                    let t = target_mutate.clone();
                    e.update(cx, |shell, cx| {
                        if let Some(entry) = shell.edit_tabs.get_mut(&t) {
                            entry.session.update_form_model(mutator, structural);
                            cx.notify();
                        }
                    });
                })
            },
        };

        views::edit::render_edit_view(&entry.session, entry.entities.as_ref(), theme, &callbacks)
    }

    fn render_pending_edit_close_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (_, dialog) = self.pending_edit_close.as_ref()?;
        let theme = OrbitTheme::get(cx).clone();
        let entity = cx.entity().clone();
        let on_cancel: crate::components::ConfirmDialogCallback = {
            let e = entity.clone();
            std::rc::Rc::new(move |_, cx| {
                e.update(cx, |shell, cx| {
                    shell.pending_edit_close = None;
                    cx.notify();
                });
            })
        };
        let on_confirm: crate::components::ConfirmDialogCallback = {
            let e = entity.clone();
            std::rc::Rc::new(move |_, cx| {
                e.update(cx, |shell, cx| {
                    shell.confirm_pending_edit_close(cx);
                });
            })
        };
        let callbacks = ConfirmDialogCallbacks {
            on_close: on_cancel.clone(),
            on_submit: on_confirm,
        };

        Some(
            div()
                .id("edit-unsaved-confirm-backdrop")
                .absolute()
                .inset_0()
                .bg(theme.surface.overlay_bg)
                .flex()
                .items_center()
                .justify_center()
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    on_cancel(window, cx);
                })
                .child(render_confirm_dialog(dialog, &theme, &callbacks))
                .into_any_element(),
        )
    }

    fn open_logs_tab(&mut self, kind: &str, namespace: &str, name: &str, cx: &mut Context<Self>) {
        let cluster_id = self.active_cluster_id().map(str::to_string);
        if let Some(cmd) = open_logs_tab_in_state(
            &mut self.tabs,
            &mut self.log_tabs,
            &mut self.next_log_stream_id,
            cluster_id.as_deref(),
            kind,
            namespace,
            name,
        ) {
            self.dispatch_command(cmd);
        }
        cx.notify();
    }

    fn restart_log_stream_for_tab(&mut self, target: &LogsTabTarget, cx: &mut Context<Self>) {
        let Some(cluster_id) = self.active_cluster_id().map(str::to_string) else {
            return;
        };
        let Some(log_state) = self.log_tabs.get_mut(target) else {
            return;
        };
        let prev_stream_id = log_state.stream_id;
        let new_stream_id = self.next_log_stream_id;
        self.next_log_stream_id = self.next_log_stream_id.saturating_add(1);
        log_state.reset_for_restart(new_stream_id);
        let cmd = ClusterBridgeCommand::StartLogStream {
            cluster_id,
            stream_id: new_stream_id,
            namespace: target.namespace.clone(),
            workload_kind: target.kind.clone(),
            workload_name: target.name.clone(),
            pod_filter: log_state.selected_pod.clone(),
            container_filter: log_state.selected_container.clone(),
            tail_lines: log_state.tail_lines,
            include_unavailable_pods: log_state.include_unavailable_pods,
        };
        self.dispatch_command(ClusterBridgeCommand::StopLogStream {
            stream_id: prev_stream_id,
        });
        self.dispatch_command(cmd);
        cx.notify();
    }

    fn cleanup_closed_log_tabs(&mut self, closed: Vec<LogsTabTarget>) {
        for cmd in cleanup_closed_log_tabs_in_state(&mut self.log_tabs, closed) {
            self.dispatch_command(cmd);
        }
    }

    fn export_logs(
        &mut self,
        target: LogsTabTarget,
        format: views::logs::LogExportFormat,
        cx: &mut Context<Self>,
    ) {
        let Some(log_state) = self.log_tabs.get(&target) else {
            return;
        };
        let rows = log_state.build_export_rows();
        let (ext, payload_res) = match format {
            views::logs::LogExportFormat::Json => (
                "json",
                format_logs_as_json(&rows).map_err(|e| format!("Failed to serialize JSON: {e}")),
            ),
            views::logs::LogExportFormat::Csv => ("csv", Ok(format_logs_as_csv(&rows))),
        };
        let payload = match payload_res {
            Ok(p) => p,
            Err(err) => {
                self.record_notification(
                    NotificationSeverity::Error,
                    "Export Logs Failed",
                    err.clone(),
                );
                let id = self.action_toast.show_error("Export Logs Failed", err);
                self.schedule_toast_dismiss(id, ActionToastKind::Error, cx);
                cx.notify();
                return;
            }
        };

        let suggested_name = format!("{}-logs.{ext}", target.name);
        let directory = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
        let rx = cx.prompt_for_new_path(&directory, Some(&suggested_name));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = rx.await else {
                return;
            };
            let write_res = cx
                .background_executor()
                .spawn(async move { std::fs::write(&path, payload).map(|()| path) })
                .await;
            let _ = this.update(cx, |shell, cx| {
                match write_res {
                    Ok(saved_path) => {
                        let msg = format!("Saved to {}", saved_path.display());
                        shell.record_notification(
                            NotificationSeverity::Success,
                            "Logs Exported",
                            msg.clone(),
                        );
                        let id = shell.action_toast.show_success("Logs Exported", msg);
                        shell.schedule_toast_dismiss(id, ActionToastKind::Success, cx);
                    }
                    Err(err) => {
                        let msg = format!("Failed to write file: {err}");
                        shell.record_notification(
                            NotificationSeverity::Error,
                            "Export Logs Failed",
                            msg.clone(),
                        );
                        let id = shell.action_toast.show_error("Export Logs Failed", msg);
                        shell.schedule_toast_dismiss(id, ActionToastKind::Error, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn copy_logs_for_tab(&mut self, target: &LogsTabTarget, cx: &mut Context<Self>) {
        if let Some(s) = self.log_tabs.get(target) {
            let text = s.copy_text();
            if !text.is_empty() {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                let id = self
                    .action_toast
                    .show_success("Copied Logs", "Copied log lines to clipboard");
                self.schedule_toast_dismiss(id, ActionToastKind::Success, cx);
                cx.notify();
            }
        }
    }

    fn render_logs_tab_content(
        &mut self,
        target: &LogsTabTarget,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let search_focus = self.log_search_focus.clone();
        let make_cb = |f: fn(&mut Self, &LogsTabTarget, &mut Window, &mut Context<Self>)| {
            let entity = cx.entity().clone();
            let target = target.clone();
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                entity.update(cx, |shell, cx| f(shell, &target, window, cx));
            })
        };

        let callbacks = views::logs::LogViewerCallbacks {
            on_cycle_pod: make_cb(|shell, target, _w, cx| {
                if let Some(s) = shell.log_tabs.get_mut(target) {
                    s.cycle_pod();
                }
                shell.restart_log_stream_for_tab(target, cx);
            }),
            on_cycle_container: make_cb(|shell, target, _w, cx| {
                if let Some(s) = shell.log_tabs.get_mut(target) {
                    s.cycle_container();
                }
                shell.restart_log_stream_for_tab(target, cx);
            }),
            on_toggle_include_unavailable: make_cb(|shell, target, _w, cx| {
                if let Some(s) = shell.log_tabs.get_mut(target) {
                    s.include_unavailable_pods = !s.include_unavailable_pods;
                }
                shell.restart_log_stream_for_tab(target, cx);
            }),
            on_cycle_tail_lines: make_cb(|shell, target, _w, cx| {
                if let Some(s) = shell.log_tabs.get_mut(target) {
                    s.cycle_tail_lines();
                }
                shell.restart_log_stream_for_tab(target, cx);
            }),
            on_focus_search: make_cb(|shell, target, window, cx| {
                if let Some(s) = shell.log_tabs.get_mut(target) {
                    s.search_focused = true;
                }
                shell.log_search_focus.focus(window, cx);
                cx.notify();
            }),
            on_clear_search: make_cb(|shell, target, _w, cx| {
                if let Some(s) = shell.log_tabs.get_mut(target) {
                    s.set_search_query(String::new());
                }
                cx.notify();
            }),
            on_prev_match: make_cb(|shell, target, _w, cx| {
                if let Some(s) = shell.log_tabs.get_mut(target) {
                    s.prev_match();
                }
                cx.notify();
            }),
            on_next_match: make_cb(|shell, target, _w, cx| {
                if let Some(s) = shell.log_tabs.get_mut(target) {
                    s.next_match();
                }
                cx.notify();
            }),
            on_toggle_pause: make_cb(|shell, target, _w, cx| {
                if let Some(s) = shell.log_tabs.get_mut(target) {
                    s.toggle_pause();
                }
                cx.notify();
            }),
            on_toggle_follow: make_cb(|shell, target, _w, cx| {
                if let Some(s) = shell.log_tabs.get_mut(target) {
                    s.toggle_follow();
                }
                cx.notify();
            }),
            on_toggle_wrap: make_cb(|shell, target, _w, cx| {
                if let Some(s) = shell.log_tabs.get_mut(target) {
                    s.toggle_wrap();
                }
                cx.notify();
            }),
            on_copy: make_cb(|shell, target, _w, cx| {
                shell.copy_logs_for_tab(target, cx);
            }),
            on_export: {
                let entity = cx.entity().clone();
                let target = target.clone();
                std::rc::Rc::new(move |format, _w, cx| {
                    entity.update(cx, |shell, cx| {
                        shell.export_logs(target.clone(), format, cx);
                    });
                })
            },
            on_line_mouse_down: {
                let entity = cx.entity().clone();
                let target = target.clone();
                std::rc::Rc::new(move |visible_idx, shift, window, cx| {
                    entity.update(cx, |shell, cx| {
                        if let Some(s) = shell.log_tabs.get_mut(&target) {
                            s.search_focused = false;
                            s.select_line(visible_idx, shift);
                            s.is_dragging_selection = true;
                        }
                        shell.focus_handle.focus(window, cx);
                        cx.notify();
                    });
                })
            },
            on_line_mouse_move: {
                let entity = cx.entity().clone();
                let target = target.clone();
                std::rc::Rc::new(move |visible_idx, _w, cx| {
                    entity.update(cx, |shell, cx| {
                        if let Some(s) = shell.log_tabs.get_mut(&target)
                            && s.is_dragging_selection
                        {
                            s.extend_drag_selection(visible_idx);
                            cx.notify();
                        }
                    });
                })
            },
            on_scroll_wheel_up: make_cb(|shell, target, _w, cx| {
                if let Some(s) = shell.log_tabs.get_mut(target)
                    && s.is_following
                {
                    s.is_following = false;
                    cx.notify();
                }
            }),
        };

        if let Some(log_state) = self.log_tabs.get_mut(target) {
            views::logs::render_logs_view(log_state, theme, &search_focus, callbacks)
        } else {
            div().into_any_element()
        }
    }

    fn move_tab_left(&mut self, tab: impl Into<navigation::WorkspaceTab>, cx: &mut Context<Self>) {
        self.tabs.move_tab_left(tab);
        self.persist_tabs();
        cx.notify();
    }

    fn move_tab_right(&mut self, tab: impl Into<navigation::WorkspaceTab>, cx: &mut Context<Self>) {
        self.tabs.move_tab_right(tab);
        self.persist_tabs();
        cx.notify();
    }

    fn reorder_tab_drop(
        &mut self,
        from_idx: usize,
        hover_idx: usize,
        pos: TabDropPosition,
        cx: &mut Context<Self>,
    ) {
        if self.tabs.apply_drop(from_idx, hover_idx, pos) {
            self.persist_tabs();
        }
        cx.notify();
    }

    fn active_cluster_id(&self) -> Option<&str> {
        self.state.active_cluster_id.as_deref()
    }

    fn is_active_view_loading(&self) -> bool {
        is_workspace_view_loading(
            self.sidebar.active_view,
            WorkspaceLoadingFlags {
                overview: self.resources.overview.status
                    == crate::state::OverviewLoadStatus::Loading,
                workloads_overview: self.resources.workloads_overview.status
                    == crate::state::WorkloadsOverviewLoadStatus::Loading,
                namespaces: self.resources.namespaces.status == NamespaceLoadStatus::Loading,
                deployments: self.resources.deployments.status
                    == crate::state::DeploymentsLoadStatus::Loading,
                statefulsets: self.resources.statefulsets.status
                    == crate::state::StatefulSetsLoadStatus::Loading,
                daemonsets: self.resources.daemonsets.status
                    == crate::state::DaemonSetsLoadStatus::Loading,
                replicasets: self.resources.replicasets.status
                    == crate::state::ReplicaSetsLoadStatus::Loading,
                jobs: self.resources.jobs.status == crate::state::JobsLoadStatus::Loading,
                cronjobs: self.resources.cronjobs.status
                    == crate::state::CronJobsLoadStatus::Loading,
                pods: self.resources.pods.status == crate::state::PodsLoadStatus::Loading,
                services: self.resources.services.status
                    == crate::state::ServicesLoadStatus::Loading,
                ingresses: self.resources.ingresses.status
                    == crate::state::IngressesLoadStatus::Loading,
                port_forwards: self.resources.port_forwards.status
                    == PortForwardsLoadStatus::Loading,
                configmaps: self.resources.configmaps.status
                    == crate::state::ConfigMapsLoadStatus::Loading,
                secrets: self.resources.secrets.status == crate::state::SecretsLoadStatus::Loading,
                persistent_volumes: self.resources.persistent_volumes.status
                    == crate::state::PersistentVolumesLoadStatus::Loading,
                persistent_volume_claims: self.resources.persistent_volume_claims.status
                    == crate::state::PersistentVolumeClaimsLoadStatus::Loading,
                storage_overview: self.resources.storage_overview.status
                    == crate::state::StorageOverviewLoadStatus::Loading,
                network_policies: self.resources.network_policies.status
                    == crate::state::NetworkPoliciesLoadStatus::Loading,
                pod_security: self.resources.pod_security.status
                    == crate::state::PodSecurityLoadStatus::Loading,
                resource_quotas: self.resources.resource_quotas.status
                    == crate::state::ResourceQuotasLoadStatus::Loading,
                hpas: self.resources.list_views.hpas.status
                    == crate::state::HpasLoadStatus::Loading,
                storage_classes: self.resources.list_views.storage_classes.status
                    == crate::state::StorageClassesLoadStatus::Loading,
                security_overview: self.resources.list_views.security_overview.status
                    == crate::state::SecurityOverviewLoadStatus::Loading,
                admission_webhooks: self.resources.list_views.admission_webhooks.status
                    == crate::state::AdmissionWebhooksLoadStatus::Loading,
                nodes: self.resources.nodes.status == crate::state::NodesLoadStatus::Loading,
                events: self.resources.events.status == EventsLoadStatus::Loading,
            },
        )
    }

    fn refresh_workspace(&mut self, cx: &mut Context<Self>) {
        self.dispatch_command(ClusterBridgeCommand::RefreshClusters);
        if let ClusterConnectionState::Connected { cluster_id, .. } = &self.state.connection_state {
            if let Some(cmd) = self.resources.overview.begin_refresh() {
                self.dispatch_command(cmd);
            }
            if self.sidebar.active_view == WorkspaceView::WorkloadsOverview
                || self.resources.workloads_overview.cluster_id.is_some()
            {
                let cmd = self
                    .resources
                    .workloads_overview
                    .begin_refresh()
                    .unwrap_or_else(|| {
                        self.resources
                            .workloads_overview
                            .begin_load_for_cluster(cluster_id)
                    });
                self.dispatch_command(cmd);
            }
            let ns_cmd = self
                .resources
                .namespaces
                .begin_refresh()
                .unwrap_or_else(|| self.resources.namespaces.begin_load_for_cluster(cluster_id));
            self.dispatch_command(ns_cmd);
            if self.sidebar.active_view == WorkspaceView::Deployments
                || self.resources.deployments.cluster_id.is_some()
            {
                let cmd = self
                    .resources
                    .deployments
                    .begin_refresh()
                    .unwrap_or_else(|| {
                        self.resources
                            .deployments
                            .begin_load_for_cluster(cluster_id)
                    });
                self.dispatch_command(cmd);
            }
            if self.sidebar.active_view == WorkspaceView::StatefulSets
                || self.resources.statefulsets.cluster_id.is_some()
            {
                let cmd = self
                    .resources
                    .statefulsets
                    .begin_refresh()
                    .unwrap_or_else(|| {
                        self.resources
                            .statefulsets
                            .begin_load_for_cluster(cluster_id)
                    });
                self.dispatch_command(cmd);
            }
            if self.sidebar.active_view == WorkspaceView::DaemonSets
                || self.resources.daemonsets.cluster_id.is_some()
            {
                let cmd = self
                    .resources
                    .daemonsets
                    .begin_refresh()
                    .unwrap_or_else(|| {
                        self.resources.daemonsets.begin_load_for_cluster(cluster_id)
                    });
                self.dispatch_command(cmd);
            }
            if self.sidebar.active_view == WorkspaceView::ReplicaSets
                || self.resources.replicasets.cluster_id.is_some()
            {
                let cmd = self
                    .resources
                    .replicasets
                    .begin_refresh()
                    .unwrap_or_else(|| {
                        self.resources
                            .replicasets
                            .begin_load_for_cluster(cluster_id)
                    });
                self.dispatch_command(cmd);
            }
            if self.sidebar.active_view == WorkspaceView::Jobs
                || self.resources.jobs.cluster_id.is_some()
            {
                let cmd = self
                    .resources
                    .jobs
                    .begin_refresh()
                    .unwrap_or_else(|| self.resources.jobs.begin_load_for_cluster(cluster_id));
                self.dispatch_command(cmd);
            }
            if self.sidebar.active_view == WorkspaceView::CronJobs
                || self.resources.cronjobs.cluster_id.is_some()
            {
                let cmd =
                    self.resources.cronjobs.begin_refresh().unwrap_or_else(|| {
                        self.resources.cronjobs.begin_load_for_cluster(cluster_id)
                    });
                self.dispatch_command(cmd);
            }
            if self.sidebar.active_view == WorkspaceView::Pods
                || self.resources.pods.cluster_id.is_some()
            {
                let cmd = self
                    .resources
                    .pods
                    .begin_refresh()
                    .unwrap_or_else(|| self.resources.pods.begin_load_for_cluster(cluster_id));
                self.dispatch_command(cmd);
            }
            if self.sidebar.active_view == WorkspaceView::Services
                || self.resources.services.cluster_id.is_some()
            {
                let cmd =
                    self.resources.services.begin_refresh().unwrap_or_else(|| {
                        self.resources.services.begin_load_for_cluster(cluster_id)
                    });
                self.dispatch_command(cmd);
            }
            if self.sidebar.active_view == WorkspaceView::Ingresses
                || self.resources.ingresses.cluster_id.is_some()
            {
                let cmd =
                    self.resources.ingresses.begin_refresh().unwrap_or_else(|| {
                        self.resources.ingresses.begin_load_for_cluster(cluster_id)
                    });
                self.dispatch_command(cmd);
            }
            if self.sidebar.active_view == WorkspaceView::PortForward
                || self.resources.port_forwards.cluster_id.is_some()
            {
                let cmd = self
                    .resources
                    .port_forwards
                    .begin_refresh()
                    .unwrap_or_else(|| {
                        self.resources
                            .port_forwards
                            .begin_load_for_cluster(cluster_id)
                    });
                self.dispatch_command(cmd);
            }
            if self.sidebar.active_view == WorkspaceView::ConfigMaps
                || self.resources.configmaps.cluster_id.is_some()
            {
                let cmd = self
                    .resources
                    .configmaps
                    .begin_refresh()
                    .unwrap_or_else(|| {
                        self.resources.configmaps.begin_load_for_cluster(cluster_id)
                    });
                self.dispatch_command(cmd);
            }
            if self.sidebar.active_view == WorkspaceView::Secrets
                || self.resources.secrets.cluster_id.is_some()
            {
                let cmd =
                    self.resources.secrets.begin_refresh().unwrap_or_else(|| {
                        self.resources.secrets.begin_load_for_cluster(cluster_id)
                    });
                self.dispatch_command(cmd);
            }
            if self.sidebar.active_view == WorkspaceView::PersistentVolumes
                || self.resources.persistent_volumes.cluster_id.is_some()
            {
                let cmd = self
                    .resources
                    .persistent_volumes
                    .begin_refresh()
                    .unwrap_or_else(|| {
                        self.resources
                            .persistent_volumes
                            .begin_load_for_cluster(cluster_id)
                    });
                self.dispatch_command(cmd);
            }
            if self.sidebar.active_view == WorkspaceView::PersistentVolumeClaims
                || self.resources.persistent_volume_claims.cluster_id.is_some()
            {
                let cmd = self
                    .resources
                    .persistent_volume_claims
                    .begin_refresh()
                    .unwrap_or_else(|| {
                        self.resources
                            .persistent_volume_claims
                            .begin_load_for_cluster(cluster_id)
                    });
                self.dispatch_command(cmd);
            }
            if self.sidebar.active_view == WorkspaceView::NetworkPolicies
                || self.resources.network_policies.cluster_id.is_some()
            {
                let cmd = self
                    .resources
                    .network_policies
                    .begin_refresh()
                    .unwrap_or_else(|| {
                        self.resources
                            .network_policies
                            .begin_load_for_cluster(cluster_id)
                    });
                self.dispatch_command(cmd);
            }
            if self.sidebar.active_view == WorkspaceView::StorageOverview
                || self.resources.storage_overview.cluster_id.is_some()
            {
                let cmd = self
                    .resources
                    .storage_overview
                    .begin_refresh()
                    .unwrap_or_else(|| {
                        self.resources
                            .storage_overview
                            .begin_load_for_cluster(cluster_id)
                    });
                self.dispatch_command(cmd);
            }
            if self.sidebar.active_view == WorkspaceView::PodSecurity
                || self.resources.pod_security.cluster_id.is_some()
            {
                let cmd = self
                    .resources
                    .pod_security
                    .begin_refresh()
                    .unwrap_or_else(|| {
                        self.resources
                            .pod_security
                            .begin_load_for_cluster(cluster_id)
                    });
                self.dispatch_command(cmd);
            }
            if self.sidebar.active_view == WorkspaceView::ResourceQuotas
                || self.resources.resource_quotas.cluster_id.is_some()
            {
                let cmd = self
                    .resources
                    .resource_quotas
                    .begin_refresh()
                    .unwrap_or_else(|| {
                        self.resources
                            .resource_quotas
                            .begin_load_for_cluster(cluster_id)
                    });
                self.dispatch_command(cmd);
            }
            for cmd in self
                .resources
                .list_views
                .refresh_commands(self.sidebar.active_view, cluster_id)
            {
                self.dispatch_command(cmd);
            }
            if self.sidebar.active_view == WorkspaceView::Nodes
                || self.resources.nodes.cluster_id.is_some()
            {
                let cmd = self
                    .resources
                    .nodes
                    .begin_refresh()
                    .unwrap_or_else(|| self.resources.nodes.begin_load_for_cluster(cluster_id));
                self.dispatch_command(cmd);
            }
            if self.sidebar.active_view == WorkspaceView::Events
                || self.resources.events.cluster_id.is_some()
            {
                let cmd =
                    self.resources.events.begin_refresh().unwrap_or_else(|| {
                        self.resources.events.begin_load_for_cluster(cluster_id)
                    });
                self.dispatch_command(cmd);
            }
        }
        cx.notify();
    }

    fn select_cluster(&mut self, cluster_id: &str, cx: &mut Context<Self>) {
        self.inline_edit.cancel();
        if let Some(cmd) = self.state.begin_switch(cluster_id) {
            self.dispatch_command(cmd);
        }
        self.resources.namespaces.close_dropdown();
        cx.notify();
    }

    pub(crate) fn begin_inline_replicas_edit(
        &mut self,
        kind: String,
        namespace: String,
        name: String,
        current_desired: i32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.suppress_inline_edit_blur.set(true);
        let draft = self
            .inline_edit
            .begin_replicas(kind, namespace, name, current_desired)
            .to_string();
        focus_and_select_all_text_input(&self.inline_edit_input, draft, window, cx);
        self.suppress_inline_edit_blur.set(false);
        cx.notify();
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn begin_inline_image_edit(
        &mut self,
        kind: String,
        namespace: String,
        name: String,
        containers: Vec<orbit_core::kubernetes::models::ContainerImageInfo>,
        images: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(draft) = self
            .inline_edit
            .begin_image(kind, namespace, name, &containers, &images)
            .map(str::to_string)
        else {
            return;
        };
        self.suppress_inline_edit_blur.set(true);
        focus_and_select_all_text_input(&self.inline_edit_input, draft, window, cx);
        self.suppress_inline_edit_blur.set(false);
        cx.notify();
    }

    pub(crate) fn commit_inline_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.inline_edit.validate_and_commit() {
            Ok(InlineEditCommit::NoChange) => {}
            Ok(InlineEditCommit::Scale { target, replicas }) => {
                if let Some(cluster_id) = self.state.active_cluster_id.clone() {
                    self.dispatch_command(ClusterBridgeCommand::ScaleWorkload {
                        cluster_id,
                        namespace: target.namespace,
                        kind: target.kind,
                        name: target.name,
                        replicas,
                    });
                }
            }
            Ok(InlineEditCommit::UpdateImage {
                target,
                container_name,
                image,
            }) => {
                if let Some(cluster_id) = self.state.active_cluster_id.clone() {
                    self.dispatch_command(ClusterBridgeCommand::UpdateWorkloadImage {
                        cluster_id,
                        namespace: target.namespace,
                        kind: target.kind,
                        name: target.name,
                        container_name,
                        image,
                    });
                }
            }
            Err(_) => {
                cx.notify();
                return;
            }
        }
        self.finish_inline_edit(window, cx);
    }

    pub(crate) fn cancel_inline_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.inline_edit.cancel();
        self.finish_inline_edit(window, cx);
    }

    fn finish_inline_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.suppress_inline_edit_blur.set(true);
        clear_text_input(&self.inline_edit_input, window, cx);
        self.focus_handle.focus(window, cx);
        self.suppress_inline_edit_blur.set(false);
        cx.notify();
    }

    pub(crate) fn cancel_inline_edit_on_blur(&mut self, cx: &mut Context<Self>) {
        if self.suppress_inline_edit_blur.get() || !self.inline_edit.is_active() {
            return;
        }
        self.inline_edit.cancel();
        cx.notify();
    }

    pub(crate) fn inline_edit_view_props(&self, cx: &Context<Self>) -> InlineEditViewProps {
        let replicas_entity = cx.entity().clone();
        let image_entity = cx.entity().clone();
        InlineEditViewProps {
            state: self.inline_edit.clone(),
            input: self.inline_edit_input.clone(),
            on_begin_replicas: std::rc::Rc::new(
                move |kind, namespace, name, desired, window, cx| {
                    replicas_entity.update(cx, |shell, cx| {
                        shell.begin_inline_replicas_edit(
                            kind,
                            namespace,
                            name,
                            desired,
                            window,
                            cx,
                        );
                    });
                },
            ),
            on_begin_image: std::rc::Rc::new(
                move |kind, namespace, name, containers, images, window, cx| {
                    image_entity.update(cx, |shell, cx| {
                        shell.begin_inline_image_edit(
                            kind,
                            namespace,
                            name,
                            containers,
                            images,
                            window,
                            cx,
                        );
                    });
                },
            ),
        }
    }

    fn reconnect_cluster(&mut self, cx: &mut Context<Self>) {
        if let Some(cmd) = self.state.begin_reconnect() {
            self.dispatch_command(cmd);
        }
        self.resources.namespaces.close_dropdown();
        cx.notify();
    }

    fn disconnect_cluster(&mut self, cx: &mut Context<Self>) {
        if let Some(cmd) = disconnect_cluster_with_state(
            &mut self.state,
            &mut self.sidebar,
            &mut self.resources,
            &mut self.tabs,
            &mut self.drawer,
        ) {
            self.dispatch_command(cmd);
        }
        self.resources.namespaces.close_dropdown();
        self.context_menu.close();
        cx.notify();
    }

    fn select_theme_mode(&mut self, mode: ThemeMode, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_dropdown.close();
        let updated = OrbitTheme::get(cx).with_mode(mode, window.appearance());
        apply_theme(updated, window, cx);
        self.settings_error = None;
        self.dispatch_command(ClusterBridgeCommand::SaveThemeMode {
            mode: mode.id().to_string(),
        });
        cx.notify();
    }

    fn toggle_experience_features(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.enable_experience_features = enabled;
        self.settings_error = None;
        self.dispatch_command(ClusterBridgeCommand::SaveEnableExperienceFeatures { enabled });
        cx.notify();
    }

    fn reset_appearance_defaults(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.select_theme_mode(ThemeMode::Dark, window, cx);
    }

    pub fn default_window_bounds(cx: &App) -> Bounds<gpui::Pixels> {
        Bounds::centered(
            None,
            size(px(Self::DEFAULT_WIDTH), px(Self::DEFAULT_HEIGHT)),
            cx,
        )
    }

    pub fn window_options_for_theme(
        bounds: Bounds<gpui::Pixels>,
        theme: &OrbitTheme,
    ) -> WindowOptions {
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_background: theme.style.window_background,
            titlebar: Some(gpui::TitlebarOptions {
                title: Some(SharedString::from(Self::WINDOW_TITLE)),
                appears_transparent: true,
                traffic_light_position: Some(gpui::point(px(12.0), px(MACOS_TRAFFIC_LIGHT_Y))),
            }),
            window_decorations: Some(WindowDecorations::Client),
            is_movable: true,
            is_resizable: true,
            ..Default::default()
        }
    }

    fn render_activity_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = OrbitTheme::get(cx).clone();
        let nav = theme.nav_selection();
        let hover_bg = theme.surface.bg_hover;
        let is_settings = self.sidebar.active_view == WorkspaceView::Settings;

        let mut categories_col = div().flex().flex_col().items_center().gap_1p5().w_full();
        for (idx, category) in SidebarCategory::ALL.iter().copied().enumerate() {
            let is_active = !is_settings
                && self.sidebar.active_category == category
                && !self.sidebar.is_collapsed;
            let is_selected_category = !is_settings && self.sidebar.active_category == category;

            categories_col = categories_col.child(
                div()
                    .id(("activity-cat-btn", idx))
                    .relative()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .w(px(40.0))
                    .h(px(36.0))
                    .rounded(theme.style.radius_control)
                    .cursor_pointer()
                    .when(is_active, |el| el.bg(nav.active_bg))
                    .hover(move |style| style.bg(hover_bg))
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        let prev_view = this.sidebar.active_view;
                        this.sidebar.toggle_category(category);
                        if this.sidebar.active_view != prev_view {
                            this.select_workspace_view(this.sidebar.active_view, cx);
                        } else {
                            cx.notify();
                        }
                    }))
                    .when(is_selected_category, |el| {
                        el.child(
                            div()
                                .absolute()
                                .left(px(-8.0))
                                .top(px(6.0))
                                .bottom(px(6.0))
                                .w(px(2.0))
                                .rounded_full()
                                .bg(nav.indicator),
                        )
                    })
                    .child(render_icon(
                        category.icon(),
                        px(18.0),
                        if is_selected_category {
                            nav.active_fg
                        } else {
                            theme.text.secondary
                        },
                    )),
            );
        }

        div()
            .id("orbit-activity-bar")
            .w(px(ACTIVITY_BAR_WIDTH))
            .flex_shrink_0()
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .py_3()
            .gap_3()
            .bg(theme.surface.bg_sidebar)
            .border_r_1()
            .border_color(theme.border.default)
            .child(categories_col)
            .child(
                div()
                    .mt_auto()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1p5()
                    .when(ORBIT_SHELL_CHROME.show_activity_settings_btn, |el| {
                        el.child(
                            div()
                                .id("activity-settings-btn")
                                .relative()
                                .flex()
                                .items_center()
                                .justify_center()
                                .w(px(40.0))
                                .h(px(34.0))
                                .rounded(theme.style.radius_control)
                                .cursor_pointer()
                                .when(is_settings, |el| el.bg(nav.active_bg))
                                .hover(move |style| style.bg(hover_bg))
                                .tooltip(|_, cx| cx.new(|_| TextTooltip::new("Settings")).into())
                                .on_click(cx.listener(|this, _event, _window, cx| {
                                    this.select_workspace_view(WorkspaceView::Settings, cx);
                                }))
                                .when(is_settings, |el| {
                                    el.child(
                                        div()
                                            .absolute()
                                            .left(px(-8.0))
                                            .top(px(6.0))
                                            .bottom(px(6.0))
                                            .w(px(2.0))
                                            .rounded_full()
                                            .bg(nav.indicator),
                                    )
                                })
                                .child(render_icon(
                                    Icon::Settings,
                                    px(18.0),
                                    if is_settings {
                                        nav.active_fg
                                    } else {
                                        theme.text.secondary
                                    },
                                )),
                        )
                    })
                    .child({
                        let tooltip_label = theme_mode_tooltip(theme.mode, theme.is_dark);
                        div()
                            .id("activity-theme-toggle-btn")
                            .relative()
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(40.0))
                            .h(px(34.0))
                            .rounded(theme.style.radius_control)
                            .cursor_pointer()
                            .hover(move |style| style.bg(hover_bg))
                            .tooltip(move |_, cx| {
                                cx.new(|_| TextTooltip::new(tooltip_label.clone())).into()
                            })
                            .on_click(cx.listener(|this, _event, window, cx| {
                                let next_mode = OrbitTheme::get(cx).mode.next();
                                this.select_theme_mode(next_mode, window, cx);
                            }))
                            .child(render_icon(
                                theme_mode_icon(theme.mode),
                                px(18.0),
                                theme.text.secondary,
                            ))
                    })
                    .child({
                        let unread = self.notifications.unread_count();
                        let is_open = self.active_shell_drawer == ActiveShellDrawer::Notifications;
                        let tooltip_label = notifications_tooltip(unread);
                        div()
                            .id("activity-notifications-btn")
                            .relative()
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(40.0))
                            .h(px(34.0))
                            .rounded(theme.style.radius_control)
                            .cursor_pointer()
                            .when(is_open, |el| el.bg(nav.active_bg))
                            .hover(move |style| style.bg(hover_bg))
                            .tooltip(move |_, cx| {
                                cx.new(|_| TextTooltip::new(tooltip_label.clone())).into()
                            })
                            .on_click(cx.listener(|this, _event, _window, cx| {
                                this.active_shell_drawer
                                    .toggle(ActiveShellDrawer::Notifications);
                                cx.notify();
                            }))
                            .when(is_open, |el| {
                                el.child(
                                    div()
                                        .absolute()
                                        .left(px(-8.0))
                                        .top(px(6.0))
                                        .bottom(px(6.0))
                                        .w(px(2.0))
                                        .rounded_full()
                                        .bg(nav.indicator),
                                )
                            })
                            .child(render_icon(
                                Icon::Bell,
                                px(18.0),
                                if is_open {
                                    nav.active_fg
                                } else {
                                    theme.text.secondary
                                },
                            ))
                            .when(unread > 0, |el| {
                                el.child(
                                    div()
                                        .absolute()
                                        .top(px(6.0))
                                        .right(px(8.0))
                                        .w(px(7.0))
                                        .h(px(7.0))
                                        .rounded_full()
                                        .bg(theme.semantic.danger.solid),
                                )
                            })
                    })
                    .child({
                        let is_open = self.active_shell_drawer == ActiveShellDrawer::UserProfile;
                        div()
                            .id("activity-profile-btn")
                            .relative()
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(40.0))
                            .h(px(34.0))
                            .rounded(theme.style.radius_control)
                            .cursor_pointer()
                            .when(is_open, |el| el.bg(nav.active_bg))
                            .hover(move |style| style.bg(hover_bg))
                            .tooltip(|_, cx| cx.new(|_| TextTooltip::new("User Profile")).into())
                            .on_click(cx.listener(|this, _event, _window, cx| {
                                this.active_shell_drawer
                                    .toggle(ActiveShellDrawer::UserProfile);
                                cx.notify();
                            }))
                            .when(is_open, |el| {
                                el.child(
                                    div()
                                        .absolute()
                                        .left(px(-8.0))
                                        .top(px(6.0))
                                        .bottom(px(6.0))
                                        .w(px(2.0))
                                        .rounded_full()
                                        .bg(nav.indicator),
                                )
                            })
                            .child(render_icon(
                                Icon::User,
                                px(18.0),
                                if is_open {
                                    nav.active_fg
                                } else {
                                    theme.text.secondary
                                },
                            ))
                    })
                    .child(
                        div()
                            .id("activity-github-btn")
                            .relative()
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(40.0))
                            .h(px(34.0))
                            .rounded(theme.style.radius_control)
                            .cursor_pointer()
                            .hover(move |style| style.bg(hover_bg))
                            .tooltip(|_, cx| {
                                cx.new(|_| TextTooltip::new("GitHub Repository")).into()
                            })
                            .on_click(|_event, _window, cx| {
                                cx.open_url(ORBIT_GITHUB_REPO_URL);
                            })
                            .child(render_icon(Icon::GitBranch, px(18.0), theme.text.secondary)),
                    ),
            )
            .into_any_element()
    }

    fn render_clusters_sidebar_content(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = OrbitTheme::get(cx).clone();
        let nav = theme.nav_selection();
        let hover_bg = theme.surface.bg_hover;
        let mono_font = theme.typography.mono_font(FontWeight::NORMAL);

        if self.state.clusters.is_empty() {
            return div()
                .flex()
                .flex_col()
                .gap_2()
                .p_2()
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .px_1()
                        .text_color(theme.text.muted)
                        .child("No kubeconfig contexts found."),
                )
                .child(
                    theme
                        .style_control(div())
                        .id("sidebar-empty-add-cluster-btn")
                        .px_2p5()
                        .py_1p5()
                        .bg(theme.accent.accent)
                        .text_color(crate::theme::rgb_hex(0xffffff))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.accent.hover))
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap_1p5()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .on_click(cx.listener(|this, _event, window, cx| {
                            this.open_add_cluster_modal(window, cx);
                        }))
                        .child(render_icon(
                            Icon::Plus,
                            px(12.0),
                            crate::theme::rgb_hex(0xffffff),
                        ))
                        .child("Add Cluster"),
                )
                .into_any_element();
        }

        let mut list = div().flex().flex_col().gap_1();
        for (idx, cluster) in self.state.clusters.iter().enumerate() {
            let cluster_id = cluster.id.clone();
            let click_cluster_id = cluster_id.clone();
            let menu_cluster_id = cluster_id.clone();
            let is_active = self.state.active_cluster_id.as_deref() == Some(cluster_id.as_str());
            let can_reconnect = is_active
                && !matches!(
                    self.state.connection_state,
                    ClusterConnectionState::Connecting { .. }
                );
            let display = cluster_display_label(cluster);
            let dot_color = cluster_dot_color(cluster, &theme);

            list = list.child(
                div()
                    .id(("sidebar-cluster-item", idx))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px_2p5()
                    .py_1p5()
                    .rounded(theme.style.radius_control)
                    .cursor_pointer()
                    .when(is_active, |el| el.bg(nav.active_bg))
                    .hover(move |style| style.bg(hover_bg))
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        this.select_cluster(&click_cluster_id, cx);
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            let connect_entity = cx.entity().clone();
                            let connect_id = menu_cluster_id.clone();
                            let reconnect_entity = cx.entity().clone();
                            let disconnect_entity = cx.entity().clone();
                            let entries = build_cluster_sidebar_context_menu_entries(
                                is_active,
                                can_reconnect,
                                move |_window, cx| {
                                    connect_entity.update(cx, |shell, cx| {
                                        shell.select_cluster(&connect_id, cx);
                                    });
                                },
                                move |_window, cx| {
                                    reconnect_entity.update(cx, |shell, cx| {
                                        shell.reconnect_cluster(cx);
                                    });
                                },
                                move |_window, cx| {
                                    disconnect_entity.update(cx, |shell, cx| {
                                        shell.disconnect_cluster(cx);
                                    });
                                },
                            );
                            this.open_context_menu(event.position, entries, window, cx);
                        }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .min_w(px(0.0))
                            .child(
                                div()
                                    .w(px(8.0))
                                    .h(px(8.0))
                                    .rounded_full()
                                    .flex_shrink_0()
                                    .bg(dot_color),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .min_w(px(0.0))
                                    .child(
                                        apply_text_step(div(), theme.typography.size_xs)
                                            .font_weight(if is_active {
                                                FontWeight::SEMIBOLD
                                            } else {
                                                FontWeight::MEDIUM
                                            })
                                            .text_color(if is_active {
                                                nav.active_fg
                                            } else {
                                                theme.text.primary
                                            })
                                            .child(display),
                                    )
                                    .when_some(cluster.server_url.clone(), |el, url| {
                                        el.child(
                                            apply_text_step(div(), theme.typography.size_3xs)
                                                .font(mono_font.clone())
                                                .text_color(theme.text.muted)
                                                .child(url),
                                        )
                                    }),
                            ),
                    ),
            );
        }

        list = list.child(
            div()
                .id("sidebar-add-cluster-btn")
                .mt_1()
                .flex()
                .items_center()
                .gap_2()
                .px_2p5()
                .py_1p5()
                .rounded(theme.style.radius_control)
                .cursor_pointer()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.accent.accent)
                .hover(move |style| style.bg(hover_bg))
                .on_click(cx.listener(|this, _event, window, cx| {
                    this.open_add_cluster_modal(window, cx);
                }))
                .child(render_icon(Icon::Plus, px(12.0), theme.accent.accent))
                .child("Add Cluster"),
        );

        list.into_any_element()
    }

    fn render_nav_items_sidebar_content(
        &self,
        category: SidebarCategory,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = OrbitTheme::get(cx).clone();
        let nav = theme.nav_selection();
        let hover_bg = theme.surface.bg_hover;
        let mut list = div().flex().flex_col().gap_1();

        for (idx, item) in category.nav_items().iter().copied().enumerate() {
            let is_active = self.sidebar.active_view == item;
            let icon_color = nav_item_icon_color(item, is_active, &theme);

            list = list.child(
                div()
                    .id(("sidebar-nav-item", idx))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px_2p5()
                    .py_1p5()
                    .rounded(theme.style.radius_control)
                    .cursor_pointer()
                    .when(is_active, |el| el.bg(nav.active_bg))
                    .hover(move |style| style.bg(hover_bg))
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        this.select_workspace_view(item, cx);
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(render_icon(item.icon(), px(15.0), icon_color))
                            .child(
                                apply_text_step(div(), theme.typography.size_xs)
                                    .font_weight(if is_active {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::MEDIUM
                                    })
                                    .text_color(if is_active {
                                        nav.active_fg
                                    } else {
                                        theme.text.primary
                                    })
                                    .child(item.label()),
                            ),
                    ),
            );
        }

        list.into_any_element()
    }

    fn render_sidebar_panel(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let category = self.sidebar.visible_panel_category()?;
        let theme = OrbitTheme::get(cx).clone();

        let body = if category == SidebarCategory::Clusters {
            self.render_clusters_sidebar_content(cx)
        } else {
            self.render_nav_items_sidebar_content(category, cx)
        };

        Some(
            div()
                .id("orbit-sidebar-panel")
                .relative()
                .w(px(self.sidebar.panel_width))
                .flex_shrink_0()
                .h_full()
                .flex()
                .flex_col()
                .bg(theme.surface.bg_sidebar)
                .border_r_1()
                .border_color(theme.border.default)
                .child(
                    div()
                        .h(px(crate::components::TAB_BAR_HEIGHT))
                        .flex_shrink_0()
                        .px_3()
                        .border_b_1()
                        .border_color(theme.border.default)
                        .flex()
                        .items_center()
                        .child(
                            apply_text_step(div(), theme.typography.size_xs)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text.muted)
                                .child(category.label().to_ascii_uppercase()),
                        ),
                )
                .child(
                    div()
                        .id("sidebar-panel-scroll")
                        .flex_1()
                        .overflow_y_scroll()
                        .p_2()
                        .child(body),
                )
                .child(
                    div()
                        .id("sidebar-resize-handle")
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .right_0()
                        .w(px(6.0))
                        .cursor(CursorStyle::ResizeLeftRight)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _event, _window, cx| {
                                this.sidebar.begin_resize();
                                cx.notify();
                            }),
                        ),
                )
                .into_any_element(),
        )
    }

    fn render_anchored_dropdown(menu: AnyElement) -> AnyElement {
        deferred(
            anchored()
                .anchor(Anchor::TopLeft)
                .offset(point(px(0.0), px(4.0)))
                .snap_to_window_with_margin(px(8.0))
                .child(menu),
        )
        .with_priority(2)
        .into_any_element()
    }

    fn render_dropdown_backdrop(
        &self,
        id: &'static str,
        on_close: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + Copy + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .id(id)
            .absolute()
            .inset_0()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _event, window, cx| {
                    cx.stop_propagation();
                    on_close(this, window, cx);
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _event, window, cx| {
                    cx.stop_propagation();
                    on_close(this, window, cx);
                    cx.notify();
                }),
            )
            .into_any_element()
    }

    pub(crate) fn render_namespace_trigger_control(
        &self,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let control_hover = theme.surface.control_hover;
        let ns_pres = namespace_trigger_presentation(
            &self.resources.namespaces,
            self.tabs.active_view(),
            theme,
        );
        let ns_chevron = dropdown_chevron_icon(self.resources.namespaces.dropdown_open);
        let ns_trigger = theme
            .style_control(div().id("namespace-selector-btn"))
            .flex()
            .items_center()
            .gap_1p5()
            .h(px(TITLEBAR_CONTROL_HEIGHT))
            .px(theme.typography.control_padding_x_sm)
            .hover(move |style| style.bg(control_hover))
            .when(self.resources.namespaces.dropdown_open, |el| {
                el.border_color(theme.accent.accent)
            })
            .cursor_pointer()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _event, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    this.dismiss_context_menu();
                    this.state.close_dropdown();
                    this.settings_dropdown.close();
                    this.toggle_namespace_dropdown(window, cx);
                }),
            )
            .child(render_icon(Icon::Layers, px(13.0), ns_pres.indicator_color))
            .child(
                apply_text_step(div(), theme.typography.size_xs)
                    .font_weight(FontWeight::MEDIUM)
                    .max_w(px(180.0))
                    .truncate()
                    .text_color(if ns_pres.is_filtered {
                        theme.text.primary
                    } else {
                        theme.text.secondary
                    })
                    .child(ns_pres.label),
            )
            .when(ns_pres.is_loading, |el| {
                el.child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .text_color(theme.text.muted)
                        .child("…"),
                )
            })
            .when(ns_pres.is_error, |el| {
                el.child(render_icon(
                    Icon::TriangleAlert,
                    px(12.0),
                    theme.semantic.danger.solid,
                ))
            })
            .child(render_icon(ns_chevron, px(13.0), theme.text.secondary));

        #[cfg(test)]
        let ns_trigger = {
            use gpui::test::TestSupportExt as _;
            ns_trigger.test_support()
        };

        div()
            .flex()
            .flex_col()
            .child(ns_trigger)
            .when(self.resources.namespaces.dropdown_open, |el| {
                el.child(Self::render_anchored_dropdown(
                    self.render_namespace_dropdown_menu(theme, cx),
                ))
            })
            .into_any_element()
    }

    fn render_titlebar_left_controls(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = OrbitTheme::get(cx).clone();
        let presentation = format_cluster_status(&self.state, &theme);
        let cluster_chevron = dropdown_chevron_icon(self.state.dropdown_open);
        let control_hover = theme.surface.control_hover;

        let cluster_trigger = theme
            .style_control(div().id("cluster-switcher-btn"))
            .flex()
            .items_center()
            .gap_2()
            .h(px(TITLEBAR_CONTROL_HEIGHT))
            .px(theme.typography.control_padding_x_sm)
            .hover(move |style| style.bg(control_hover))
            .when(self.state.dropdown_open, |el| {
                el.border_color(theme.accent.accent)
            })
            .cursor_pointer()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _event, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    this.dismiss_context_menu();
                    this.resources.namespaces.close_dropdown();
                    this.settings_dropdown.close();
                    this.state.toggle_dropdown();
                    cx.notify();
                }),
            )
            .child(
                div()
                    .w(px(8.0))
                    .h(px(8.0))
                    .rounded_full()
                    .flex_shrink_0()
                    .bg(presentation.color),
            )
            .child(
                apply_text_step(div(), theme.typography.size_xs)
                    .font_weight(FontWeight::MEDIUM)
                    .max_w(px(220.0))
                    .truncate()
                    .child(presentation.pill_label),
            )
            .child(
                apply_text_step(div(), theme.typography.size_xs)
                    .text_color(theme.text.muted)
                    .flex_shrink_0()
                    .child(presentation.status_label),
            )
            .child(render_icon(cluster_chevron, px(13.0), theme.text.secondary));

        #[cfg(test)]
        let cluster_trigger = {
            use gpui::test::TestSupportExt as _;
            cluster_trigger.test_support()
        };

        let cluster_control =
            div()
                .flex()
                .flex_col()
                .child(cluster_trigger)
                .when(self.state.dropdown_open, |el| {
                    el.child(Self::render_anchored_dropdown(
                        self.render_cluster_dropdown_menu(&theme, cx),
                    ))
                });

        div()
            .flex()
            .items_center()
            .gap_1p5()
            .child(cluster_control)
            .into_any_element()
    }

    fn render_titlebar_right_controls(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = OrbitTheme::get(cx).clone();
        let control_hover = theme.surface.control_hover;
        let is_refreshing = self.is_active_view_loading();

        let command_palette_btn = theme
            .style_control(div().id("command-palette-trigger-btn"))
            .flex()
            .items_center()
            .gap_1p5()
            .h(px(TITLEBAR_CONTROL_HEIGHT))
            .px(theme.typography.control_padding_x_sm)
            .hover(move |style| style.bg(control_hover))
            .cursor_pointer()
            .occlude()
            .tooltip(|_window, cx| {
                cx.new(|_| {
                    TextTooltip::new(format!(
                        "Command Palette ({})",
                        primary_shortcut_label("K")
                    ))
                })
                .into()
            })
            .on_mouse_down(MouseButton::Left, |_event, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(cx.listener(|this, _event, window, cx| {
                this.toggle_command_palette(window, cx);
            }))
            .child(render_icon(Icon::Search, px(13.0), theme.text.muted))
            .child(
                apply_text_step(div(), theme.typography.size_xs)
                    .text_color(theme.text.muted)
                    .child("Search..."),
            )
            .child(
                apply_text_step(div(), theme.typography.size_3xs)
                    .px_1p5()
                    .py(px(1.0))
                    .rounded(theme.style.radius_control)
                    .bg(theme.surface.bg_panel)
                    .border_1()
                    .border_color(theme.border.default)
                    .font(theme.typography.mono_font(FontWeight::MEDIUM))
                    .text_color(theme.text.muted)
                    .child(primary_shortcut_label("K")),
            );

        let refresh_btn = theme
            .style_control(div().id("refresh-clusters-btn"))
            .flex()
            .items_center()
            .gap_1p5()
            .h(px(TITLEBAR_CONTROL_HEIGHT))
            .px(theme.typography.control_padding_x_sm)
            .when(is_refreshing, |el| el.opacity(0.6))
            .when(!is_refreshing, |el| {
                el.hover(move |style| style.bg(control_hover))
                    .cursor_pointer()
            })
            .occlude()
            .tooltip(|_window, cx| cx.new(|_| TextTooltip::new("Refresh workspace (R)")).into())
            .on_mouse_down(MouseButton::Left, |_event, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(cx.listener(|this, _event, _window, cx| {
                if !this.is_active_view_loading() {
                    this.refresh_workspace(cx);
                }
            }))
            .child(render_icon(
                Icon::RefreshCw,
                px(13.0),
                if is_refreshing {
                    theme.text.muted
                } else {
                    theme.text.secondary
                },
            ))
            .child(
                apply_text_step(div(), theme.typography.size_xs)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if is_refreshing {
                        theme.text.muted
                    } else {
                        theme.text.primary
                    })
                    .child(if is_refreshing {
                        "Refreshing..."
                    } else {
                        "Refresh"
                    }),
            );

        let switch_btn = theme
            .style_control(div().id("switch-to-old-ui"))
            .flex()
            .items_center()
            .gap_1p5()
            .h(px(TITLEBAR_CONTROL_HEIGHT))
            .px(theme.typography.control_padding_x_sm)
            .hover(move |style| style.bg(control_hover))
            .cursor_pointer()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_event, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(cx.listener(|_this, _event, _window, cx| {
                cx.quit();
            }))
            .child(render_icon(Icon::LogOut, px(13.0), theme.text.secondary))
            .child(
                apply_text_step(div(), theme.typography.size_xs)
                    .font_weight(FontWeight::MEDIUM)
                    .child("Switch to Old UI"),
            );

        #[cfg(test)]
        let (command_palette_btn, refresh_btn, switch_btn) = {
            use gpui::test::TestSupportExt as _;
            (
                command_palette_btn.test_support(),
                refresh_btn.test_support(),
                switch_btn.test_support(),
            )
        };

        div()
            .flex()
            .items_center()
            .gap_1p5()
            .child(command_palette_btn)
            .child(refresh_btn)
            .child(switch_btn)
            .into_any_element()
    }

    fn render_error_banner(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.state.error_banner_dismissed {
            return None;
        }
        let message = self.state.kubeconfig_error.as_ref()?.clone();
        let theme = OrbitTheme::get(cx).clone();
        let control_hover = theme.surface.control_hover;

        Some(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .px_4()
                .py_2p5()
                .rounded(theme.style.radius_control)
                .bg(theme.semantic.danger.soft)
                .border_1()
                .border_color(theme.semantic.danger.solid)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .child(render_icon(
                                    Icon::CircleAlert,
                                    px(13.0),
                                    theme.semantic.danger.solid,
                                ))
                                .child(
                                    apply_text_step(div(), theme.typography.size_xs)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.semantic.danger.solid)
                                        .child("KUBECONFIG ERROR"),
                                ),
                        )
                        .child(
                            apply_text_step(div(), theme.typography.size_xs)
                                .text_color(theme.text.primary)
                                .child(message),
                        ),
                )
                .child(
                    div()
                        .id("dismiss-error-banner-btn")
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_2()
                        .py_1()
                        .rounded(theme.style.radius_control)
                        .cursor_pointer()
                        .text_color(theme.text.secondary)
                        .hover(move |style| style.bg(control_hover))
                        .on_click(cx.listener(|this, _event, _window, cx| {
                            this.state.dismiss_error_banner();
                            cx.notify();
                        }))
                        .child(render_icon(Icon::X, px(12.0), theme.text.secondary))
                        .child(apply_text_step(div(), theme.typography.size_xs).child("Dismiss")),
                )
                .into_any_element(),
        )
    }

    fn render_cluster_dropdown_menu(
        &self,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let control_hover = theme.surface.control_hover;
        let mono_font = theme.typography.mono_font(FontWeight::NORMAL);
        let mut list = div().flex().flex_col().gap_1().p_1p5();

        if self.state.clusters.is_empty() {
            list = list.child(
                apply_text_step(div(), theme.typography.size_xs)
                    .px_3()
                    .py_4()
                    .text_color(theme.text.muted)
                    .child("No kubeconfig contexts found in ~/.kube/config or custom kubeconfig paths."),
            );
        } else {
            for (idx, cluster) in self.state.clusters.iter().enumerate() {
                let cluster_id = cluster.id.clone();
                let is_active =
                    self.state.active_cluster_id.as_deref() == Some(cluster_id.as_str());
                let display = cluster_display_label(cluster);
                let show_raw = display != cluster.name;
                let dot_color = cluster_dot_color(cluster, theme);

                list = list.child(
                    div()
                        .id(("dropdown-cluster-row", idx))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .px_3()
                        .py_2()
                        .rounded(theme.style.radius_control)
                        .cursor_pointer()
                        .when(is_active, |el| el.bg(theme.accent.soft))
                        .hover(move |style| style.bg(control_hover))
                        .on_click(cx.listener(move |this, _event, _window, cx| {
                            this.select_cluster(&cluster_id, cx);
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2p5()
                                .child(div().w(px(8.0)).h(px(8.0)).rounded_full().bg(dot_color))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap_0p5()
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_2()
                                                .child(
                                                    apply_text_step(
                                                        div(),
                                                        theme.typography.size_sm,
                                                    )
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .child(display),
                                                )
                                                .when(show_raw, |el| {
                                                    el.child(
                                                        apply_text_step(
                                                            div(),
                                                            theme.typography.size_xs,
                                                        )
                                                        .font(mono_font.clone())
                                                        .text_color(theme.text.muted)
                                                        .child(cluster.name.clone()),
                                                    )
                                                }),
                                        )
                                        .when_some(cluster.server_url.clone(), |el, url| {
                                            el.child(
                                                apply_text_step(div(), theme.typography.size_xs)
                                                    .font(mono_font.clone())
                                                    .text_color(theme.text.secondary)
                                                    .child(url),
                                            )
                                        }),
                                ),
                        )
                        .when(is_active, |el| {
                            el.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(render_icon(Icon::Check, px(12.0), theme.accent.accent))
                                    .child(
                                        apply_text_step(div(), theme.typography.size_xs)
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.accent.accent)
                                            .child("Active"),
                                    ),
                            )
                        }),
                );
            }
        }

        theme
            .style_overlay(div().id("cluster-dropdown-menu"))
            .w(px(400.0))
            .max_h(px(420.0))
            .overflow_y_scroll()
            .on_mouse_down(MouseButton::Left, |_event, _window, cx| {
                cx.stop_propagation();
            })
            .on_mouse_down(MouseButton::Right, |_event, _window, cx| {
                cx.stop_propagation();
            })
            .child(
                apply_text_step(div(), theme.typography.size_xs)
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(theme.border.default)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text.muted)
                    .child(format!(
                        "KUBECONFIG CONTEXTS ({})",
                        self.state.clusters.len()
                    )),
            )
            .child(list)
            .child(
                div()
                    .border_t_1()
                    .border_color(theme.border.default)
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .id("dropdown-add-cluster-btn")
                            .px_3()
                            .py_2()
                            .flex()
                            .items_center()
                            .gap_2()
                            .cursor_pointer()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.accent.accent)
                            .hover(move |s| s.bg(control_hover))
                            .on_click(cx.listener(|this, _event, window, cx| {
                                this.open_add_cluster_modal(window, cx);
                            }))
                            .child(render_icon(Icon::Plus, px(12.0), theme.accent.accent))
                            .child("Add Cluster"),
                    )
                    .when(dropdown_can_disconnect(&self.state), |el| {
                        el.child(
                            div()
                                .id("dropdown-disconnect-cluster-btn")
                                .px_3()
                                .py_2()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .cursor_pointer()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.semantic.danger.solid)
                                .hover(move |s| s.bg(control_hover))
                                .on_click(cx.listener(|this, _event, _window, cx| {
                                    this.disconnect_cluster(cx);
                                }))
                                .child(render_icon(
                                    Icon::Unplug,
                                    px(12.0),
                                    theme.semantic.danger.solid,
                                ))
                                .child("Disconnect"),
                        )
                    }),
            )
            .into_any_element()
    }

    fn render_namespace_search_input(
        &self,
        theme: &OrbitTheme,
        _cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .px_3()
            .py_2()
            .border_b_1()
            .border_color(theme.border.default)
            .child(render_text_input(
                TextInputProps::new("namespace-search-input", &self.namespace_search_input)
                    .prefix_icon(Icon::Search)
                    .cleanable(true),
                theme,
            ))
            .into_any_element()
    }

    fn render_namespace_all_option(
        &self,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let control_hover = theme.surface.control_hover;
        let is_all = self
            .active_namespaced_view()
            .is_none_or(|view| self.resources.namespaces.view_filter(view).is_all_namespaces());

        div()
            .id("namespace-option-all")
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .px_2p5()
            .py_1p5()
            .rounded(theme.style.radius_control)
            .cursor_pointer()
            .when(is_all, |el| el.bg(theme.accent.soft))
            .hover(move |style| style.bg(control_hover))
            .on_click(cx.listener(|this, _event, _window, cx| {
                if let Some(view) = this.active_namespaced_view() {
                    let cleared = this
                        .resources
                        .namespaces
                        .select_all_namespaces_for_view(view);
                    this.apply_namespace_selection_change(view, cleared, cx);
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(render_icon(
                        Icon::Layers,
                        px(13.0),
                        if is_all {
                            theme.accent.accent
                        } else {
                            theme.text.secondary
                        },
                    ))
                    .child(
                        apply_text_step(div(), theme.typography.size_sm)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text.primary)
                            .child("All Namespaces"),
                    ),
            )
            .when(is_all, |el| {
                el.child(render_icon(Icon::Check, px(13.0), theme.accent.accent))
            })
            .into_any_element()
    }

    fn render_namespace_option_row(
        &self,
        idx: usize,
        ns: &orbit_core::kubernetes::models::NamespaceInfo,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let control_hover = theme.surface.control_hover;
        let ns_name = ns.name.clone();
        let is_selected = self.active_namespaced_view().is_some_and(|view| {
            self.resources
                .namespaces
                .view_filter(view)
                .active_selection()
                .iter()
                .any(|s| s == &ns_name)
        });
        let non_active_status = (ns.status != "Active").then(|| ns.status.clone());

        div()
            .id(("namespace-option-row", idx))
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .px_2p5()
            .py_1p5()
            .rounded(theme.style.radius_control)
            .cursor_pointer()
            .when(is_selected, |el| el.bg(theme.accent.soft))
            .hover(move |style| style.bg(control_hover))
            .on_click(cx.listener(move |this, _event, _window, cx| {
                if let Some(view) = this.active_namespaced_view() {
                    let updated = this
                        .resources
                        .namespaces
                        .toggle_namespace_for_view(view, &ns_name);
                    this.apply_namespace_selection_change(view, updated, cx);
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .min_w(px(0.0))
                    .child(
                        div()
                            .w(px(14.0))
                            .h(px(14.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(theme.style.radius_control)
                            .border_1()
                            .border_color(if is_selected {
                                theme.accent.accent
                            } else {
                                theme.border.strong
                            })
                            .when(is_selected, |el| {
                                el.bg(theme.accent.accent).child(render_icon(
                                    Icon::Check,
                                    px(10.0),
                                    theme.text.on_accent,
                                ))
                            }),
                    )
                    .child(
                        apply_text_step(div(), theme.typography.size_sm)
                            .font_weight(if is_selected {
                                FontWeight::MEDIUM
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(theme.text.primary)
                            .child(ns.name.clone()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .when_some(non_active_status, |el, phase| {
                        el.child(
                            apply_text_step(div(), theme.typography.size_xs)
                                .text_color(theme.semantic.warning.solid)
                                .child(phase),
                        )
                    })
                    .when(ns.is_system, |el| {
                        el.child(
                            apply_text_step(div(), theme.typography.size_xs)
                                .px_1p5()
                                .py_0p5()
                                .rounded(theme.style.radius_control)
                                .bg(theme.surface.bg_hover)
                                .text_color(theme.text.muted)
                                .child("system"),
                        )
                    }),
            )
            .into_any_element()
    }

    fn render_namespace_list_body(&self, theme: &OrbitTheme, cx: &mut Context<Self>) -> AnyElement {
        let control_hover = theme.surface.control_hover;
        let filtered = self.resources.namespaces.filtered_namespaces();
        let mut list = div()
            .id("namespace-dropdown-scroll-list")
            .flex()
            .flex_col()
            .gap_0p5()
            .p_1p5()
            .max_h(px(300.0))
            .overflow_y_scroll()
            .child(self.render_namespace_all_option(theme, cx));

        if self.resources.namespaces.status == NamespaceLoadStatus::Loading
            && self.resources.namespaces.namespaces.is_empty()
        {
            return list
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .px_3()
                        .py_3()
                        .text_color(theme.text.muted)
                        .child("Loading namespaces..."),
                )
                .into_any_element();
        }

        if self.resources.namespaces.status == NamespaceLoadStatus::Error {
            let err_msg = self
                .resources
                .namespaces
                .error_message
                .clone()
                .unwrap_or_else(|| "Failed to load namespaces.".to_string());
            return list
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .px_2p5()
                        .py_2()
                        .rounded(theme.style.radius_control)
                        .bg(theme.semantic.danger.soft)
                        .child(
                            apply_text_step(div(), theme.typography.size_xs)
                                .flex_1()
                                .text_color(theme.semantic.danger.solid)
                                .child(err_msg),
                        )
                        .child(
                            theme
                                .style_control(div().id("namespace-retry-btn"))
                                .px_2()
                                .py_1()
                                .cursor_pointer()
                                .hover(move |style| style.bg(control_hover))
                                .on_click(cx.listener(|this, _event, _window, cx| {
                                    if let Some(cmd) = this.resources.namespaces.begin_refresh() {
                                        this.dispatch_command(cmd);
                                    }
                                    cx.notify();
                                }))
                                .child(
                                    apply_text_step(div(), theme.typography.size_xs)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text.primary)
                                        .child("Retry"),
                                ),
                        ),
                )
                .into_any_element();
        }

        if filtered.is_empty() {
            let empty_msg = if self.resources.namespaces.search_query.trim().is_empty() {
                "No namespaces found in this cluster.".to_string()
            } else {
                format!(
                    "No namespaces match \"{}\".",
                    self.resources.namespaces.search_query.trim()
                )
            };
            return list
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .px_3()
                        .py_3()
                        .text_color(theme.text.muted)
                        .child(empty_msg),
                )
                .into_any_element();
        }

        for (idx, ns) in filtered.into_iter().enumerate() {
            list = list.child(self.render_namespace_option_row(idx, ns, theme, cx));
        }

        list.into_any_element()
    }

    fn render_namespace_dropdown_menu(
        &self,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        theme
            .style_overlay(div().id("namespace-dropdown-menu"))
            .w(px(320.0))
            .capture_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key.eq_ignore_ascii_case("escape") {
                    window.prevent_default();
                    cx.stop_propagation();
                    this.close_namespace_dropdown(window, cx);
                }
            }))
            .on_mouse_down(MouseButton::Left, |_event, _window, cx| {
                cx.stop_propagation();
            })
            .on_mouse_down(MouseButton::Right, |_event, _window, cx| {
                cx.stop_propagation();
            })
            .child(self.render_namespace_search_input(theme, cx))
            .child(self.render_namespace_list_body(theme, cx))
            .into_any_element()
    }

    fn render_workspace_view_header(
        &self,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let view = self.sidebar.active_view;
        let resource_kind = should_show_header_kind_badge(view)
            .then(|| view.resource_kind())
            .flatten();
        let show_namespace_trigger = should_show_in_view_namespace_trigger(
            &self.state.connection_state,
            self.tabs.active_tab().as_ref(),
        );

        div()
            .w_full()
            .flex()
            .items_start()
            .justify_between()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                apply_text_step(div(), theme.typography.size_lg)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme.text.primary)
                                    .child(view.label()),
                            )
                            .when_some(resource_kind, |el, kind| {
                                let color = theme.k8s_color(kind);
                                el.child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1p5()
                                        .px_2()
                                        .py_0p5()
                                        .rounded(theme.style.radius_control)
                                        .bg(theme.surface.bg_panel)
                                        .border_1()
                                        .border_color(theme.border.default)
                                        .child(render_icon(view.icon(), px(12.0), color))
                                        .child(
                                            apply_text_step(div(), theme.typography.size_2xs)
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(theme.text.secondary)
                                                .child(format!("{kind:?}")),
                                        ),
                                )
                            }),
                    )
                    .child(
                        apply_text_step(div(), theme.typography.size_xs)
                            .text_color(theme.text.secondary)
                            .child(view.description()),
                    ),
            )
            .when(show_namespace_trigger, |el| {
                el.child(self.render_namespace_trigger_control(theme, cx))
            })
            .into_any_element()
    }

    fn render_settings_workspace(&self, theme: &OrbitTheme, cx: &mut Context<Self>) -> AnyElement {
        let sidebar_status = if self.sidebar.is_collapsed {
            "Collapsed".to_string()
        } else {
            format!("Expanded ({:.0}px)", self.sidebar.panel_width)
        };
        let config_file_path = OrbitConfig::file_path().map(|p| p.display().to_string());
        let model = views::settings::SettingsViewModel {
            theme,
            resolved_system_is_dark: self.resolved_system_is_dark,
            enable_experience_features: self.enable_experience_features,
            config_file_path,
            sidebar_status,
            save_error: self.settings_error.as_deref(),
            dropdown: &self.settings_dropdown,
        };

        let mode_entity = cx.entity().clone();
        let exp_entity = cx.entity().clone();
        let reset_entity = cx.entity().clone();
        let toggle_dropdown_entity = cx.entity().clone();
        let hover_dropdown_entity = cx.entity().clone();

        let callbacks = views::settings::SettingsCallbacks {
            on_select_theme_mode: std::rc::Rc::new(move |mode, window, cx| {
                mode_entity.update(cx, |shell, cx| shell.select_theme_mode(mode, window, cx));
            }),
            on_toggle_experience_features: std::rc::Rc::new(move |enabled, _window, cx| {
                exp_entity.update(cx, |shell, cx| {
                    shell.toggle_experience_features(enabled, cx)
                });
            }),
            on_reset_appearance: std::rc::Rc::new(move |window, cx| {
                reset_entity.update(cx, |shell, cx| shell.reset_appearance_defaults(window, cx));
            }),
            on_toggle_dropdown: std::rc::Rc::new(move |kind, window, cx| {
                toggle_dropdown_entity.update(cx, |shell, cx| {
                    shell.state.close_dropdown();
                    shell.resources.namespaces.close_dropdown();
                    shell.dismiss_context_menu();
                    let current_theme = OrbitTheme::get(cx);
                    let current_index = match kind {
                        views::settings::SettingsDropdownKind::ThemeMode => {
                            views::settings::theme_mode_index(current_theme.mode)
                        }
                    };
                    shell.settings_dropdown.toggle(kind, current_index);
                    if shell.settings_dropdown.is_any_open() {
                        shell.focus_handle.focus(window, cx);
                    }
                    cx.notify();
                });
            }),
            on_hover_dropdown_option: std::rc::Rc::new(move |idx, _window, cx| {
                hover_dropdown_entity.update(cx, |shell, cx| {
                    if shell.settings_dropdown.highlighted_index != idx {
                        shell.settings_dropdown.set_highlight(idx);
                        cx.notify();
                    }
                });
            }),
        };

        views::settings::render_settings_view(&model, &callbacks)
    }

    fn render_connecting_workspace(
        cluster_id: &str,
        display_name: &str,
        theme: &OrbitTheme,
    ) -> AnyElement {
        let mono_font = theme.typography.mono_font(FontWeight::NORMAL);
        theme
            .style_card(div())
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.surface.bg_panel)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_3()
                    .p_6()
                    .child(
                        apply_text_step(div(), theme.typography.size_xs)
                            .px_3()
                            .py_1()
                            .rounded(theme.style.radius_control)
                            .bg(theme.semantic.warning.soft)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.semantic.warning.solid)
                            .child("CONNECTING"),
                    )
                    .child(
                        apply_text_step(div(), theme.typography.size_base)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("Connecting to {display_name}...")),
                    )
                    .child(
                        apply_text_step(div(), theme.typography.size_xs)
                            .font(mono_font)
                            .text_color(theme.text.muted)
                            .child(format!(
                                "Context: {cluster_id} • Probing Kubernetes API server (10s timeout)"
                            )),
                    ),
            )
            .into_any_element()
    }

    fn record_notification(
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

    fn render_shell_drawer_overlay(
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
                        on_copy: std::rc::Rc::new(move |text, _w, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(text));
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

    fn dismiss_overlays(&mut self) {
        self.dismiss_context_menu();
        self.tabs.close_picker();
        self.command_palette.close();
        self.state.dropdown_open = false;
        self.resources.namespaces.close_dropdown();
        self.settings_dropdown.close();
        self.active_shell_drawer.close();
    }

    fn toggle_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.command_palette.is_open {
            self.close_command_palette(window, cx);
        } else {
            self.dismiss_overlays();
            self.command_palette.open();
            self.command_palette_focus.focus(window, cx);
            cx.notify();
        }
    }

    fn close_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.command_palette.close();
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    fn execute_command_palette_action(
        &mut self,
        action: CommandPaletteAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.command_palette.close();
        self.focus_handle.focus(window, cx);
        match action {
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

    fn render_command_palette_overlay_view(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.command_palette.is_open {
            return None;
        }
        let theme = OrbitTheme::get(cx).clone();
        let catalog = build_command_palette_items(
            &self.state.clusters,
            self.state.active_cluster_id.as_deref(),
            &self.resources.namespaces,
            self.tabs.active_view(),
        );
        let filtered = self.command_palette.filter_items(&catalog);
        let exec_entity = cx.entity().clone();
        let clear_entity = cx.entity().clone();
        let close_entity = cx.entity().clone();
        Some(render_command_palette_overlay(
            &self.command_palette,
            &filtered,
            &theme,
            &self.command_palette_focus,
            self.command_palette_focus.is_focused(window),
            CommandPaletteCallbacks {
                on_execute: std::rc::Rc::new(move |action, window, cx| {
                    exec_entity.update(cx, |shell, cx| {
                        shell.execute_command_palette_action(action, window, cx);
                    });
                }),
                on_clear_query: std::rc::Rc::new(move |window, cx| {
                    clear_entity.update(cx, |shell, cx| {
                        shell.command_palette.clear_query();
                        shell.command_palette_focus.focus(window, cx);
                        cx.notify();
                    });
                }),
                on_close: std::rc::Rc::new(move |window, cx| {
                    close_entity.update(cx, |shell, cx| {
                        shell.close_command_palette(window, cx);
                    });
                }),
            },
        ))
    }

    fn apply_focus_target(&self, target: ShellFocusTarget, window: &mut Window, cx: &mut App) {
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

    fn toggle_namespace_dropdown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        clear_text_input(&self.namespace_search_input, window, cx);
        self.resources.namespaces.toggle_dropdown();
        self.apply_focus_target(
            focus_target_for_namespace_dropdown_transition(self.resources.namespaces.dropdown_open),
            window,
            cx,
        );
        cx.notify();
    }

    fn close_namespace_dropdown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.resources.namespaces.close_dropdown();
        clear_text_input(&self.namespace_search_input, window, cx);
        self.apply_focus_target(
            focus_target_for_namespace_dropdown_transition(false),
            window,
            cx,
        );
        cx.notify();
    }

    fn open_or_toggle_picker(&mut self, toggle: bool, window: &mut Window, cx: &mut Context<Self>) {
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

    fn build_tab_context_menu_callbacks(cx: &Context<Self>) -> TabContextMenuCallbacks {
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

    fn render_tab_bar(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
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

    fn is_settings_dropdown_visible(&self) -> bool {
        self.sidebar.active_view == WorkspaceView::Settings
            && !self
                .tabs
                .active_tab()
                .as_ref()
                .is_some_and(WorkspaceTab::is_ephemeral)
            && self.settings_dropdown.is_any_open()
    }

    fn render_workspace(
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

    fn render_footer(&self, cx: &mut Context<Self>) -> AnyElement {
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

impl Render for OrbitShell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
                if !this.add_cluster.is_open
                    && this.port_forward_modal.is_none()
                    && !this.workload_action_modal.is_open()
                    && this.pending_edit_close.is_none()
                {
                    this.toggle_command_palette(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleSidebar, _window, cx| {
                if !this.add_cluster.is_open
                    && this.port_forward_modal.is_none()
                    && !this.workload_action_modal.is_open()
                    && this.pending_edit_close.is_none()
                {
                    this.sidebar.toggle_collapse();
                    cx.notify();
                }
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if this.add_cluster.is_open {
                    let key = event.keystroke.key.to_ascii_lowercase();
                    let shift = event.keystroke.modifiers.shift;
                    if !(event.keystroke.modifiers.control
                        || event.keystroke.modifiers.alt
                        || event.keystroke.modifiers.platform)
                    {
                        match this.add_cluster.handle_key_input(&key, shift) {
                            AddClusterKeyResult::CloseModal => {
                                this.close_add_cluster_modal(window, cx);
                                return;
                            }
                            AddClusterKeyResult::Submit => {
                                this.submit_add_cluster(cx);
                                return;
                            }
                            AddClusterKeyResult::Consumed => {
                                if key == "tab"
                                    && let (Some(field), Some(inputs)) =
                                        (this.add_cluster.focused_field, &this.add_cluster_inputs)
                                {
                                    inputs.focus_field(field, window, cx);
                                }
                                cx.notify();
                                return;
                            }
                            AddClusterKeyResult::Ignored => {}
                        }
                    }
                    return;
                }
                if this.port_forward_modal.is_some() {
                    if !(event.keystroke.modifiers.control
                        || event.keystroke.modifiers.alt
                        || event.keystroke.modifiers.platform)
                    {
                        let key = event.keystroke.key.to_ascii_lowercase();
                        let res = this
                            .port_forward_modal
                            .as_mut()
                            .map(|m| m.handle_key_input(&key, event.keystroke.key_char.as_deref()))
                            .unwrap_or(PortForwardModalKeyResult::Ignored);
                        match res {
                            PortForwardModalKeyResult::Cancel => {
                                this.close_port_forward_modal();
                                this.focus_handle.focus(window, cx);
                                cx.notify();
                            }
                            PortForwardModalKeyResult::Submit => {
                                this.submit_port_forward_modal(cx);
                            }
                            PortForwardModalKeyResult::Handled => {
                                if key == "tab"
                                    && let Some(field) =
                                        this.port_forward_modal.as_ref().map(|m| m.active_field)
                                {
                                    this.focus_port_forward_field(field, window, cx);
                                }
                                cx.notify();
                            }
                            PortForwardModalKeyResult::Ignored => {}
                        }
                    }
                    return;
                }
                if this.pending_edit_close.is_some() {
                    if !(event.keystroke.modifiers.control
                        || event.keystroke.modifiers.alt
                        || event.keystroke.modifiers.platform)
                    {
                        let key = event.keystroke.key.to_ascii_lowercase();
                        let res = this
                            .pending_edit_close
                            .as_mut()
                            .map(|(_, d)| {
                                d.handle_key_input(&key, event.keystroke.key_char.as_deref())
                            })
                            .unwrap_or(ConfirmDialogKeyResult::Ignored);
                        match res {
                            ConfirmDialogKeyResult::Cancel => {
                                this.pending_edit_close = None;
                                cx.notify();
                            }
                            ConfirmDialogKeyResult::Submit => {
                                this.confirm_pending_edit_close(cx);
                            }
                            ConfirmDialogKeyResult::Handled => {
                                cx.notify();
                            }
                            ConfirmDialogKeyResult::Ignored => {}
                        }
                    }
                    return;
                }
                if this.workload_action_modal.is_open() {
                    if !(event.keystroke.modifiers.control
                        || event.keystroke.modifiers.alt
                        || event.keystroke.modifiers.platform)
                    {
                        let key = event.keystroke.key.to_ascii_lowercase();
                        match this
                            .workload_action_modal
                            .handle_key_input(&key, event.keystroke.key_char.as_deref())
                        {
                            WorkloadActionModalKeyResult::Cancel => {
                                this.workload_action_modal.close();
                                cx.notify();
                            }
                            WorkloadActionModalKeyResult::Submit => {
                                this.submit_workload_action_modal(cx);
                            }
                            WorkloadActionModalKeyResult::Handled => {
                                cx.notify();
                            }
                            WorkloadActionModalKeyResult::Ignored => {}
                        }
                    }
                    return;
                }
                if this.command_palette.is_open {
                    if !(event.keystroke.modifiers.control
                        || event.keystroke.modifiers.alt
                        || event.keystroke.modifiers.platform)
                    {
                        let key = event.keystroke.key.to_ascii_lowercase();
                        let catalog = build_command_palette_items(
                            &this.state.clusters,
                            this.state.active_cluster_id.as_deref(),
                            &this.resources.namespaces,
                            this.tabs.active_view(),
                        );
                        let filtered = this.command_palette.filter_items(&catalog);
                        match this.command_palette.handle_key_input(
                            &key,
                            event.keystroke.key_char.as_deref(),
                            filtered.len(),
                        ) {
                            crate::components::CommandPaletteKeyResult::Close => {
                                this.focus_handle.focus(window, cx);
                                cx.notify();
                            }
                            crate::components::CommandPaletteKeyResult::Execute(idx) => {
                                if let Some(item) = filtered.get(idx) {
                                    this.execute_command_palette_action(
                                        item.action.clone(),
                                        window,
                                        cx,
                                    );
                                }
                            }
                            crate::components::CommandPaletteKeyResult::Handled => {
                                cx.notify();
                            }
                            crate::components::CommandPaletteKeyResult::Ignored => {}
                        }
                    }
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
                    let search_focused = this.log_tabs.get(&target).is_some_and(|s| s.search_focused);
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
            .when_some(self.render_add_cluster_modal_overlay(cx), |el, overlay| {
                el.child(overlay)
            })
            .when_some(
                self.render_workload_action_modal_overlay(cx),
                |el, overlay| el.child(overlay),
            )
            .when_some(self.render_pending_edit_close_overlay(cx), |el, overlay| {
                el.child(overlay)
            })
            .when_some(self.render_port_forward_modal_overlay(cx), |el, overlay| {
                el.child(overlay)
            })
            .when_some(self.render_action_toast_overlay_view(cx), |el, overlay| {
                el.child(overlay)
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
            .when_some(
                self.render_command_palette_overlay_view(window, cx),
                |el, overlay| el.child(overlay),
            )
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

pub fn gpui_exit_code_for_window_open(open_failed: bool) -> std::process::ExitCode {
    if open_failed {
        std::process::ExitCode::FAILURE
    } else {
        std::process::ExitCode::SUCCESS
    }
}

fn main() -> std::process::ExitCode {
    let config = OrbitConfig::load();
    let open_failed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let open_failed_for_run = std::sync::Arc::clone(&open_failed);

    gpui::application()
        .with_assets(gpui::assets::Assets)
        .run(move |cx: &mut App| {
        gpui::init(cx);
        views::edit::register_yaml_language_config(cx);

        if let Err(err) = crate::icons::register_lucide_font(cx) {
            tracing::warn!(error = %err, "Failed to register embedded Lucide icon font");
        }

        cx.bind_keys([
            gpui::KeyBinding::new("ctrl-k", OpenCommandPalette, None),
            gpui::KeyBinding::new("cmd-k", OpenCommandPalette, None),
            gpui::KeyBinding::new("ctrl-b", ToggleSidebar, None),
            gpui::KeyBinding::new("cmd-b", ToggleSidebar, None),
        ]);

        cx.on_window_closed(|cx, _window_id| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let initial_theme = OrbitTheme::from_config(&config, WindowAppearance::Dark);
        let bounds = OrbitShell::default_window_bounds(cx);
        let options = OrbitShell::window_options_for_theme(bounds, &initial_theme);
        let config_for_window = config.clone();

        if let Err(err) = gpui::open_window(options, cx, move |window, cx| {
            let resolved_theme = OrbitTheme::from_config(&config_for_window, window.appearance());
            apply_theme(resolved_theme, window, cx);
            cx.new(|cx| OrbitShell::new(&config_for_window, window, cx))
        }) {
            eprintln!("Failed to open Orbit GPUI window: {err}");
            open_failed_for_run.store(true, std::sync::atomic::Ordering::SeqCst);
            cx.quit();
        }
    });

    gpui_exit_code_for_window_open(open_failed.load(std::sync::atomic::Ordering::SeqCst))
}

pub const fn workspace_drawer_stacks_as_overlay() -> bool {
    true
}

fn table_container_width(viewport_width: f32, sidebar: &SidebarLayoutState) -> f32 {
    let sidebar_width = if sidebar.is_collapsed {
        ACTIVITY_BAR_WIDTH
    } else {
        ACTIVITY_BAR_WIDTH + sidebar.panel_width
    };
    (viewport_width - sidebar_width).max(320.0)
}

#[cfg(test)]
#[path = "tests/main.rs"]
mod tests;
