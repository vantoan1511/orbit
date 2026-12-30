use gpui::{App, Rgba, Window};
use lucide_icons::Icon;
use orbit_core::kubernetes::models::ClusterInfo;
use tokio::sync::mpsc;

use crate::components::ContextMenuEntry;
use crate::navigation::{self, ACTIVITY_BAR_WIDTH, LogsTabTarget, SidebarLayoutState, WorkspaceView};
#[cfg(test)]
use crate::navigation::WorkspaceTab;
#[cfg(test)]
use crate::shell::coordinator::LogBridgeApplyOutcome;
use crate::state::{
    ClusterBridgeEvent, ClusterConnectionState, ClusterSwitcherState, NamespaceFilterState,
    NamespaceLoadStatus, WatchResourceKind,
};
use crate::theme::{OrbitTheme, sync_native_titlebar_appearance};
pub const MAX_EVENTS_PER_FRAME_BATCH: usize = 128;
pub const FRAME_PACING_INTERVAL: std::time::Duration = std::time::Duration::from_millis(16);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BatchApplySummary {
    pub should_notify: bool,
    pub pure_watch_batch: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct PendingStoreNotifications {
    pub watch_kinds: std::collections::BTreeMap<WatchResourceKind, bool>,
    pub log_targets: Vec<LogsTabTarget>,
}

impl PendingStoreNotifications {
    pub fn record_watch(&mut self, kind: WatchResourceKind, namespaces_changed: bool) {
        self.watch_kinds
            .entry(kind)
            .and_modify(|flag| *flag |= namespaces_changed)
            .or_insert(namespaces_changed);
    }

    pub fn record_log_target(&mut self, target: LogsTabTarget) {
        if !self.log_targets.contains(&target) {
            self.log_targets.push(target);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.watch_kinds.is_empty() && self.log_targets.is_empty()
    }
}

#[cfg(test)]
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

gpui::actions!(
    orbit_shell,
    [
        OpenCommandPalette,
        CommandPaletteNextCategory,
        CommandPalettePrevCategory,
        ToggleSidebar,
        OpenSettings,
        ToggleTerminal,
        SplitPaneRight,
        SplitPaneDown
    ]
);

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
    if has_primary_mod && (key.eq_ignore_ascii_case("k") || key.eq_ignore_ascii_case("p")) {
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellFocusTarget {
    ShellRoot,
    PickerSearch,
    NamespaceSearch(String),
}

pub const fn focus_target_for_picker_transition(picker_open: bool) -> ShellFocusTarget {
    if picker_open {
        ShellFocusTarget::PickerSearch
    } else {
        ShellFocusTarget::ShellRoot
    }
}

pub fn focus_target_for_namespace_dropdown_transition(
    tab_id: &str,
    dropdown_open: bool,
) -> ShellFocusTarget {
    if dropdown_open {
        ShellFocusTarget::NamespaceSearch(tab_id.to_string())
    } else {
        ShellFocusTarget::ShellRoot
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusTone {
    Muted,
    Warning,
    Success,
    Danger,
}

impl StatusTone {
    pub fn kit_color(self, theme: &gpui::component::theme::Theme) -> gpui::Hsla {
        match self {
            Self::Muted => theme.muted_foreground,
            Self::Warning => theme.warning,
            Self::Success => theme.success,
            Self::Danger => theme.danger,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusPresentation {
    pub status_label: &'static str,
    pub tone: StatusTone,
    pub pill_label: String,
}

pub fn format_cluster_status(state: &ClusterSwitcherState) -> StatusPresentation {
    match &state.connection_state {
        ClusterConnectionState::Disconnected => StatusPresentation {
            status_label: "Disconnected",
            tone: StatusTone::Muted,
            pill_label: "Select Cluster".to_string(),
        },
        ClusterConnectionState::Connecting { display_name, .. } => StatusPresentation {
            status_label: "Connecting",
            tone: StatusTone::Warning,
            pill_label: display_name.clone(),
        },
        ClusterConnectionState::Connected { display_name, .. } => StatusPresentation {
            status_label: "Connected",
            tone: StatusTone::Success,
            pill_label: display_name.clone(),
        },
        ClusterConnectionState::Unreachable { display_name, .. } => StatusPresentation {
            status_label: "Unreachable",
            tone: StatusTone::Danger,
            pill_label: display_name.clone(),
        },
        ClusterConnectionState::Error { display_name, .. } => StatusPresentation {
            status_label: "Error",
            tone: StatusTone::Danger,
            pill_label: display_name
                .clone()
                .unwrap_or_else(|| "Select Cluster".to_string()),
        },
    }
}

pub(crate) fn cluster_display_label(cluster: &ClusterInfo) -> String {
    cluster
        .alias
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| cluster.name.clone())
}

pub(crate) fn apply_theme_with_backdrop(
    updated: OrbitTheme,
    has_wallpaper_backdrop: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let effective_bg = crate::theme::ui_bridge::effective_window_backdrop_mode(
        updated.glass_background,
        has_wallpaper_backdrop,
    );
    sync_native_titlebar_appearance(window, &updated);
    crate::theme::kit_bridge::sync_kit_theme(&updated, cx);
    crate::theme::ui_bridge::sync_ui_theme(&updated, cx);
    cx.set_global(updated);
    effective_bg.apply_to_window(window);
}

pub(crate) fn apply_theme(updated: OrbitTheme, window: &mut Window, cx: &mut App) {
    apply_theme_with_backdrop(updated, false, window, cx);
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
            | WorkspaceView::ServiceAccounts
            | WorkspaceView::Roles
            | WorkspaceView::RoleBindings
            | WorkspaceView::ClusterRoles
            | WorkspaceView::ClusterRoleBindings
            | WorkspaceView::Nodes
            | WorkspaceView::Events
            | WorkspaceView::HelmReleases
            | WorkspaceView::CustomResourceDefinitions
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
    pub service_accounts: bool,
    pub roles: bool,
    pub role_bindings: bool,
    pub cluster_roles: bool,
    pub cluster_role_bindings: bool,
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
        WorkspaceView::ServiceAccounts => loading.service_accounts,
        WorkspaceView::Roles => loading.roles,
        WorkspaceView::RoleBindings => loading.role_bindings,
        WorkspaceView::ClusterRoles => loading.cluster_roles,
        WorkspaceView::ClusterRoleBindings => loading.cluster_role_bindings,
        WorkspaceView::Nodes => loading.nodes,
        WorkspaceView::Events => loading.events,
        WorkspaceView::HelmReleases => false,
        WorkspaceView::CustomResourceDefinitions => false,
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
    show_header_sidebar_toggle_btn: true,
};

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

pub const fn workspace_drawer_stacks_as_overlay() -> bool {
    true
}

pub(crate) fn table_container_width(viewport_width: f32, sidebar: &SidebarLayoutState) -> f32 {
    let sidebar_width = if sidebar.is_collapsed {
        ACTIVITY_BAR_WIDTH
    } else {
        ACTIVITY_BAR_WIDTH + sidebar.panel_width
    };
    (viewport_width - sidebar_width).max(320.0)
}
