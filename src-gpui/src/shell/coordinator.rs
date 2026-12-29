use std::collections::{BTreeSet, HashMap};

use crate::components::{
    ActionToastKind, ActionToastState, ConfirmDialogSpec, ConfirmDialogState, NotificationSeverity,
    ResourceDrawerTarget,
};
use crate::navigation::{EditTabTarget, LogsTabTarget, SidebarLayoutState, WorkspaceView};
use crate::state::{
    AddClusterModalState, ClusterBridgeCommand, ClusterBridgeEvent, ClusterConnectionState,
    ClusterSwitcherState, EditClusterModalState, PendingMutationKind, PortForwardsState,
    ResourceWatchPayload, WatchResourceKind, WorkloadActionKind, WorkspaceResourcesState,
    WorkspaceTabsState,
};
use crate::views;
use crate::{PortForwardModalState, ResourceDrawerState, WorkloadActionModalState};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WatchApplyOutcome {
    pub mutated: bool,
    pub affects_active_ui: bool,
}

/// Computes the deterministic, deduplicated set of Kubernetes watchers that should be active
/// for the currently open tabs and active view (`Namespaces` is always included).
pub fn desired_watch_kinds(
    tabs: &WorkspaceTabsState,
    active_view: WorkspaceView,
) -> Vec<WatchResourceKind> {
    let mut kinds = BTreeSet::new();
    kinds.insert(WatchResourceKind::Namespaces);
    if let Some(kind) = WatchResourceKind::from_workspace_view(active_view) {
        kinds.insert(kind);
    }
    for view in tabs.open_views() {
        if let Some(kind) = WatchResourceKind::from_workspace_view(view) {
            kinds.insert(kind);
        }
    }
    kinds.into_iter().collect()
}

/// Emits `SyncActiveWatchers` when connected and the desired watcher set (or cluster/generation)
/// differs from the last dispatched sync.
pub fn sync_active_watchers_command(
    state: &ClusterSwitcherState,
    resources: &mut WorkspaceResourcesState,
    tabs: &WorkspaceTabsState,
    active_view: WorkspaceView,
) -> Option<ClusterBridgeCommand> {
    let ClusterConnectionState::Connected { cluster_id, .. } = &state.connection_state else {
        return None;
    };
    let kinds = desired_watch_kinds(tabs, active_view);
    let generation = resources.watch_generation;
    if resources.last_synced_watch_cluster.as_deref() == Some(cluster_id.as_str())
        && resources.last_synced_watch_generation == generation
        && resources.last_synced_watch_kinds == kinds
    {
        return None;
    }
    resources.last_synced_watch_cluster = Some(cluster_id.clone());
    resources.last_synced_watch_generation = generation;
    resources.last_synced_watch_kinds = kinds.clone();
    Some(ClusterBridgeCommand::SyncActiveWatchers {
        cluster_id: cluster_id.clone(),
        generation,
        kinds,
    })
}

pub(crate) fn drawer_target_matches_watch_kind(
    target: &ResourceDrawerTarget,
    kind: WatchResourceKind,
) -> bool {
    if kind == WatchResourceKind::Events && target.supports_events() {
        return true;
    }
    match target {
        ResourceDrawerTarget::Deployment { .. } => kind == WatchResourceKind::Deployments,
        ResourceDrawerTarget::StatefulSet { .. } => kind == WatchResourceKind::StatefulSets,
        ResourceDrawerTarget::DaemonSet { .. } => kind == WatchResourceKind::DaemonSets,
        ResourceDrawerTarget::ReplicaSet { .. } => kind == WatchResourceKind::ReplicaSets,
        ResourceDrawerTarget::Job { .. } => kind == WatchResourceKind::Jobs,
        ResourceDrawerTarget::CronJob { .. } => kind == WatchResourceKind::CronJobs,
        ResourceDrawerTarget::Pod { .. } => kind == WatchResourceKind::Pods,
        ResourceDrawerTarget::Service { .. } => kind == WatchResourceKind::Services,
        ResourceDrawerTarget::Ingress { .. } => kind == WatchResourceKind::Ingresses,
        ResourceDrawerTarget::ConfigMap { .. } => kind == WatchResourceKind::ConfigMaps,
        ResourceDrawerTarget::Secret { .. } => kind == WatchResourceKind::Secrets,
        ResourceDrawerTarget::PersistentVolume { .. } => {
            kind == WatchResourceKind::PersistentVolumes
        }
        ResourceDrawerTarget::PersistentVolumeClaim { .. } => {
            kind == WatchResourceKind::PersistentVolumeClaims
        }
        ResourceDrawerTarget::NetworkPolicy { .. } => {
            matches!(
                kind,
                WatchResourceKind::NetworkPolicies | WatchResourceKind::SecurityOverview
            )
        }
        ResourceDrawerTarget::PodSecurity { .. } => {
            matches!(
                kind,
                WatchResourceKind::PodSecurity | WatchResourceKind::SecurityOverview
            )
        }
        ResourceDrawerTarget::ResourceQuota { .. } | ResourceDrawerTarget::LimitRange { .. } => {
            matches!(
                kind,
                WatchResourceKind::ResourceQuotas | WatchResourceKind::SecurityOverview
            )
        }
        ResourceDrawerTarget::Hpa { .. } => kind == WatchResourceKind::Hpas,
        ResourceDrawerTarget::StorageClass { .. } => kind == WatchResourceKind::StorageClasses,
        ResourceDrawerTarget::AdmissionWebhook { .. } => {
            matches!(
                kind,
                WatchResourceKind::AdmissionWebhooks | WatchResourceKind::SecurityOverview
            )
        }
        ResourceDrawerTarget::ServiceAccount { .. } => kind == WatchResourceKind::ServiceAccounts,
        ResourceDrawerTarget::Role { .. } => kind == WatchResourceKind::Roles,
        ResourceDrawerTarget::RoleBinding { .. } => kind == WatchResourceKind::RoleBindings,
        ResourceDrawerTarget::ClusterRole { .. } => kind == WatchResourceKind::ClusterRoles,
        ResourceDrawerTarget::ClusterRoleBinding { .. } => {
            kind == WatchResourceKind::ClusterRoleBindings
        }
        ResourceDrawerTarget::SecurityPolicy { .. } => kind == WatchResourceKind::SecurityOverview,
        ResourceDrawerTarget::Node { .. } => kind == WatchResourceKind::Nodes,
        ResourceDrawerTarget::Namespace { .. } => kind == WatchResourceKind::Namespaces,
        ResourceDrawerTarget::Event { .. } => kind == WatchResourceKind::Events,
        ResourceDrawerTarget::CustomResourceDefinition { .. }
        | ResourceDrawerTarget::CustomResource { .. }
        | ResourceDrawerTarget::HelmRelease { .. } => false,
    }
}

/// Applies a live `ResourceWatchPayload` to `WorkspaceResourcesState` and reports whether
/// the update is visibly relevant to the active view, open drawer, or namespace header.
pub fn apply_resource_watch_update(
    resources: &mut WorkspaceResourcesState,
    cluster_id: &str,
    generation: u64,
    payload: ResourceWatchPayload,
    active_view: WorkspaceView,
    drawer_target: Option<&ResourceDrawerTarget>,
) -> (WatchApplyOutcome, Vec<ClusterBridgeCommand>) {
    apply_resource_watch_update_for_views(
        resources,
        cluster_id,
        generation,
        payload,
        &[active_view],
        drawer_target,
    )
}

/// Applies a live `ResourceWatchPayload` to `WorkspaceResourcesState` and reports whether
/// the update is visibly relevant to any visible split pane view, open drawer, or namespace header.
pub fn apply_resource_watch_update_for_views(
    resources: &mut WorkspaceResourcesState,
    cluster_id: &str,
    generation: u64,
    payload: ResourceWatchPayload,
    visible_views: &[WorkspaceView],
    drawer_target: Option<&ResourceDrawerTarget>,
) -> (WatchApplyOutcome, Vec<ClusterBridgeCommand>) {
    let kind = payload.kind();
    let mut follow_ups = Vec::new();
    let mutated = match payload {
        ResourceWatchPayload::Namespaces(update) => {
            let (changed, pruned) = resources
                .namespaces
                .apply_watch_update(cluster_id, generation, update);
            if changed {
                resources
                    .namespaces_view
                    .reconcile_checked_rows(&resources.namespaces.namespaces);
            }
            for (view_id, pruned_selection) in pruned {
                follow_ups.push(ClusterBridgeCommand::SaveNamespaceSelection {
                    cluster_id: cluster_id.to_string(),
                    view_id,
                    namespaces: pruned_selection,
                });
            }
            changed
        }
        ResourceWatchPayload::Deployments(update) => resources
            .deployments
            .apply_watch_update(cluster_id, generation, update),
        ResourceWatchPayload::StatefulSets(update) => resources
            .statefulsets
            .apply_watch_update(cluster_id, generation, update),
        ResourceWatchPayload::DaemonSets(update) => resources
            .daemonsets
            .apply_watch_update(cluster_id, generation, update),
        ResourceWatchPayload::ReplicaSets(update) => resources
            .replicasets
            .apply_watch_update(cluster_id, generation, update),
        ResourceWatchPayload::Jobs(update) => resources
            .jobs
            .apply_watch_update(cluster_id, generation, update),
        ResourceWatchPayload::CronJobs(update) => resources
            .cronjobs
            .apply_watch_update(cluster_id, generation, update),
        ResourceWatchPayload::Pods(update) => resources
            .pods
            .apply_pod_watch_update(cluster_id, generation, update),
        ResourceWatchPayload::PodMetrics(metrics) => resources
            .pods
            .apply_pod_metrics_batch(cluster_id, generation, &metrics),
        ResourceWatchPayload::Services(update) => resources
            .services
            .apply_watch_update(cluster_id, generation, update),
        ResourceWatchPayload::ServiceEndpoints(update) => resources
            .services
            .apply_endpoints_watch_update(cluster_id, generation, update),
        ResourceWatchPayload::Ingresses(update) => resources
            .ingresses
            .apply_watch_update(cluster_id, generation, update),
        ResourceWatchPayload::ConfigMaps(update) => resources
            .configmaps
            .apply_watch_update(cluster_id, generation, update),
        ResourceWatchPayload::Secrets(update) => resources
            .secrets
            .apply_watch_update(cluster_id, generation, update),
        ResourceWatchPayload::PersistentVolumes(update) => resources
            .persistent_volumes
            .apply_watch_update(cluster_id, generation, update),
        ResourceWatchPayload::PersistentVolumeClaims(update) => resources
            .persistent_volume_claims
            .apply_watch_update(cluster_id, generation, update),
        ResourceWatchPayload::StorageClasses(update) => resources
            .list_views
            .storage_classes
            .apply_watch_update(cluster_id, generation, update),
        ResourceWatchPayload::Hpas(update) => resources
            .list_views
            .hpas
            .apply_watch_update(cluster_id, generation, update),
        ResourceWatchPayload::NetworkPolicies(update) => resources
            .network_policies
            .apply_watch_update(cluster_id, generation, update),
        ResourceWatchPayload::PodSecurity(update) => resources
            .pod_security
            .apply_watch_update(cluster_id, generation, update),
        ResourceWatchPayload::ResourceQuotas { prefix, update } => resources
            .resource_quotas
            .apply_watch_update_prefixed(cluster_id, generation, prefix, update),
        ResourceWatchPayload::AdmissionWebhooks { prefix, update } => resources
            .list_views
            .admission_webhooks
            .apply_watch_update_prefixed(cluster_id, generation, prefix, update),
        ResourceWatchPayload::ServiceAccounts(update) => resources
            .list_views
            .service_accounts
            .apply_watch_update(cluster_id, generation, update),
        ResourceWatchPayload::Roles(update) => resources
            .list_views
            .roles
            .apply_watch_update(cluster_id, generation, update),
        ResourceWatchPayload::RoleBindings(update) => resources
            .list_views
            .role_bindings
            .apply_watch_update(cluster_id, generation, update),
        ResourceWatchPayload::ClusterRoles(update) => resources
            .list_views
            .cluster_roles
            .apply_watch_update(cluster_id, generation, update),
        ResourceWatchPayload::ClusterRoleBindings(update) => resources
            .list_views
            .cluster_role_bindings
            .apply_watch_update(cluster_id, generation, update),
        ResourceWatchPayload::SecurityOverview { prefix, update } => resources
            .list_views
            .security_overview
            .apply_watch_update_prefixed(cluster_id, generation, prefix, update),
        ResourceWatchPayload::Nodes(update) => resources
            .nodes
            .apply_watch_update(cluster_id, generation, update),
        ResourceWatchPayload::Events(update) => resources
            .events
            .apply_watch_update(cluster_id, generation, update),
    };

    let visible =
        crate::shell::dock::watch_update_affects_visible_views(visible_views, kind, drawer_target);

    (
        WatchApplyOutcome {
            mutated,
            affects_active_ui: mutated && visible,
        },
        follow_ups,
    )
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KeyShortcutModifiers {
    pub ctrl: bool,
    pub shift: bool,
    pub platform: bool,
}

pub fn select_workspace_view_with_state(
    state: &ClusterSwitcherState,
    sidebar: &mut SidebarLayoutState,
    resources: &mut WorkspaceResourcesState,
    view: WorkspaceView,
) -> Option<ClusterBridgeCommand> {
    sidebar.select_view(view);
    load_command_for_active_view(state, resources, Some(view))
}

pub fn select_workspace_view_with_tabs(
    state: &ClusterSwitcherState,
    sidebar: &mut SidebarLayoutState,
    resources: &mut WorkspaceResourcesState,
    tabs: &mut WorkspaceTabsState,
    view: WorkspaceView,
) -> Vec<ClusterBridgeCommand> {
    let mut commands = Vec::new();
    tabs.open_tab(view);
    if let Some(cmd) = select_workspace_view_with_state(state, sidebar, resources, view) {
        commands.push(cmd);
    }
    if let Some(sync_cmd) =
        sync_active_watchers_command(state, resources, tabs, sidebar.active_view)
    {
        commands.push(sync_cmd);
    }
    if let Some(save_cmd) = tabs.persistence_command() {
        commands.push(save_cmd);
    }
    commands
}

pub fn load_command_for_active_view(
    state: &ClusterSwitcherState,
    resources: &mut WorkspaceResourcesState,
    view: Option<WorkspaceView>,
) -> Option<ClusterBridgeCommand> {
    resources.load_command_for_active_view(state, view)
}

pub fn reset_all_workspace_states_for_disconnect(resources: &mut WorkspaceResourcesState) {
    resources.reset_all_for_disconnect();
}

#[cfg(test)]
pub fn disconnect_cluster_with_state(
    state: &mut ClusterSwitcherState,
    sidebar: &mut SidebarLayoutState,
    resources: &mut WorkspaceResourcesState,
    tabs: &mut WorkspaceTabsState,
    drawer: &mut ResourceDrawerState,
) -> Option<ClusterBridgeCommand> {
    let cmd = state.begin_disconnect()?;
    reset_all_workspace_states_for_disconnect(resources);
    tabs.clear_active_cluster();
    drawer.reset_for_context_change();
    sidebar.on_cluster_disconnected();
    Some(cmd)
}

pub fn apply_cluster_event_with_tabs(
    state: &mut ClusterSwitcherState,
    sidebar: &mut SidebarLayoutState,
    resources: &mut WorkspaceResourcesState,
    tabs: &mut WorkspaceTabsState,
    event: ClusterBridgeEvent,
) -> Vec<ClusterBridgeCommand> {
    if state.is_stale_transition_event(&event) {
        return Vec::new();
    }
    let is_reused_connect = matches!(
        &event,
        ClusterBridgeEvent::ClusterConnected {
            reused_connection: true,
            ..
        }
    );
    let is_connected = !is_reused_connect
        && matches!(
            &event,
            ClusterBridgeEvent::ClusterConnected { .. }
                | ClusterBridgeEvent::ClusterAdded {
                    switch_outcome: Some(orbit_core::kubernetes::manager::ClusterSwitchOutcome {
                        healthy: true,
                        ..
                    }),
                    ..
                }
                | ClusterBridgeEvent::ClusterUpdated(
                    orbit_core::kubernetes::kubeconfig_import::UpdateClusterOutcome {
                        reconnected: true,
                        switch_outcome: Some(
                            orbit_core::kubernetes::manager::ClusterSwitchOutcome {
                                healthy: true,
                                ..
                            }
                        ),
                        ..
                    },
                )
        );
    let is_disconnected = matches!(&event, ClusterBridgeEvent::ClusterDisconnected { .. });
    let was_unreachable = matches!(
        state.connection_state,
        ClusterConnectionState::Unreachable { .. }
    );
    let live_refresh_context = match &event {
        ClusterBridgeEvent::KubeconfigLiveSynced {
            active_context_name,
            active_refresh:
                Some(orbit_core::kubernetes::manager::ClusterSwitchOutcome {
                    healthy: true, ..
                }),
            ..
        } if state.active_cluster_id.is_some()
            && state.active_cluster_id.as_deref() == active_context_name.as_deref() =>
        {
            active_context_name.clone()
        }
        _ => None,
    };
    let mut commands = apply_cluster_event_with_workspace(state, sidebar, resources, event);

    if is_connected {
        if let Some(id) = state.active_cluster_id.clone() {
            let restored = tabs.activate_cluster(&id);
            sidebar.sync_for_view(restored);
            if let Some(load_cmd) = load_command_for_active_view(state, resources, restored)
                && !commands.contains(&load_cmd)
            {
                commands.push(load_cmd);
            }
            if let Some(sync_cmd) =
                sync_active_watchers_command(state, resources, tabs, sidebar.active_view)
            {
                commands.push(sync_cmd);
            }
        }
    } else if is_reused_connect {
        if let Some(sync_cmd) =
            sync_active_watchers_command(state, resources, tabs, sidebar.active_view)
        {
            commands.push(sync_cmd);
        }
    } else if is_disconnected {
        if let Some(next_id) = state.active_cluster_id.clone() {
            let restored = tabs.activate_cluster(&next_id);
            sidebar.sync_for_view(restored);
        } else {
            tabs.clear_active_cluster();
            sidebar.on_cluster_disconnected();
        }
    } else if live_refresh_context.is_some() {
        if was_unreachable
            && let Some(load_cmd) =
                load_command_for_active_view(state, resources, Some(sidebar.active_view))
            && !commands.contains(&load_cmd)
        {
            commands.push(load_cmd);
        }
        if let Some(sync_cmd) =
            sync_active_watchers_command(state, resources, tabs, sidebar.active_view)
        {
            commands.push(sync_cmd);
        }
    }

    commands
}

pub fn handle_tab_shortcut_with_state(
    state: &ClusterSwitcherState,
    sidebar: &mut SidebarLayoutState,
    resources: &mut WorkspaceResourcesState,
    tabs: &mut WorkspaceTabsState,
    key: &str,
    modifiers: KeyShortcutModifiers,
) -> (bool, Vec<ClusterBridgeCommand>) {
    if !(modifiers.ctrl || modifiers.platform) {
        return (false, Vec::new());
    }

    let handled = if key.eq_ignore_ascii_case("tab") {
        if modifiers.shift {
            tabs.activate_prev_tab();
        } else {
            tabs.activate_next_tab();
        }
        true
    } else if key.eq_ignore_ascii_case("w") {
        tabs.close_active_tab();
        true
    } else {
        false
    };

    if !handled {
        return (false, Vec::new());
    }

    let active = tabs.active_view();
    sidebar.sync_for_view(active);

    let mut commands = Vec::new();
    if let Some(cmd) = load_command_for_active_view(state, resources, active) {
        commands.push(cmd);
    }
    if let Some(sync_cmd) =
        sync_active_watchers_command(state, resources, tabs, sidebar.active_view)
    {
        commands.push(sync_cmd);
    }
    if let Some(save_cmd) = tabs.persistence_command() {
        commands.push(save_cmd);
    }

    (true, commands)
}

pub fn apply_cluster_event_with_workspace(
    state: &mut ClusterSwitcherState,
    sidebar: &mut SidebarLayoutState,
    resources: &mut WorkspaceResourcesState,
    event: ClusterBridgeEvent,
) -> Vec<ClusterBridgeCommand> {
    if state.is_stale_transition_event(&event) {
        return Vec::new();
    }
    let mut commands = Vec::new();
    match event {
        ClusterBridgeEvent::ClusterConnected {
            reused_connection: true,
            ..
        } => {
            state.apply_event(event);
            sidebar.on_cluster_connected();
        }
        ClusterBridgeEvent::ClusterConnected { .. }
        | ClusterBridgeEvent::ClusterAdded {
            switch_outcome:
                Some(orbit_core::kubernetes::manager::ClusterSwitchOutcome { healthy: true, .. }),
            ..
        }
        | ClusterBridgeEvent::ClusterUpdated(
            orbit_core::kubernetes::kubeconfig_import::UpdateClusterOutcome {
                reconnected: true,
                switch_outcome:
                    Some(orbit_core::kubernetes::manager::ClusterSwitchOutcome {
                        healthy: true,
                        ..
                    }),
                ..
            },
        ) => {
            state.apply_event(event);
            sidebar.on_cluster_connected();
            resources.namespaces_view.reset_for_cluster();
            if let Some(id) = state.active_cluster_id.as_deref() {
                resources.begin_watch_session();
                commands.push(resources.overview.begin_load_for_cluster(id));
                if let Some(cmd) = resources.overview.begin_telemetry_load() {
                    commands.push(cmd);
                }
                commands.push(resources.namespaces.begin_load_for_cluster(id));
                commands.push(resources.crds.begin_load_for_cluster(id, false));
                resources.dynamic_resources.reset_for_disconnected();

                macro_rules! sync_view_on_connect {
                    ($view:expr, $target:expr) => {
                        if sidebar.active_view == $view {
                            commands.push($target.begin_load_for_cluster(id));
                        } else {
                            $target.reset_for_cluster(id);
                        }
                    };
                }

                sync_view_on_connect!(
                    WorkspaceView::WorkloadsOverview,
                    resources.workloads_overview
                );
                sync_view_on_connect!(WorkspaceView::Deployments, resources.deployments);
                sync_view_on_connect!(WorkspaceView::StatefulSets, resources.statefulsets);
                sync_view_on_connect!(WorkspaceView::DaemonSets, resources.daemonsets);
                sync_view_on_connect!(WorkspaceView::ReplicaSets, resources.replicasets);
                sync_view_on_connect!(WorkspaceView::Jobs, resources.jobs);
                sync_view_on_connect!(WorkspaceView::CronJobs, resources.cronjobs);
                sync_view_on_connect!(WorkspaceView::Pods, resources.pods);
                sync_view_on_connect!(WorkspaceView::Services, resources.services);
                sync_view_on_connect!(WorkspaceView::Ingresses, resources.ingresses);
                sync_view_on_connect!(WorkspaceView::ConfigMaps, resources.configmaps);
                sync_view_on_connect!(WorkspaceView::Secrets, resources.secrets);
                sync_view_on_connect!(
                    WorkspaceView::PersistentVolumes,
                    resources.persistent_volumes
                );
                sync_view_on_connect!(
                    WorkspaceView::PersistentVolumeClaims,
                    resources.persistent_volume_claims
                );
                sync_view_on_connect!(WorkspaceView::NetworkPolicies, resources.network_policies);
                sync_view_on_connect!(WorkspaceView::StorageOverview, resources.storage_overview);
                sync_view_on_connect!(WorkspaceView::PodSecurity, resources.pod_security);
                sync_view_on_connect!(WorkspaceView::ResourceQuotas, resources.resource_quotas);
                sync_view_on_connect!(WorkspaceView::Nodes, resources.nodes);
                sync_view_on_connect!(WorkspaceView::Events, resources.events);
                resources
                    .list_views
                    .on_cluster_connected(sidebar.active_view, id, &mut commands);
            }
        }
        ClusterBridgeEvent::ClusterUnreachable { .. }
        | ClusterBridgeEvent::ConnectionError { .. }
        | ClusterBridgeEvent::ClusterDisconnected { .. }
        | ClusterBridgeEvent::ClusterAdded {
            switch_outcome:
                Some(orbit_core::kubernetes::manager::ClusterSwitchOutcome { healthy: false, .. }),
            ..
        }
        | ClusterBridgeEvent::ClusterUpdated(
            orbit_core::kubernetes::kubeconfig_import::UpdateClusterOutcome {
                reconnected: true,
                switch_outcome:
                    Some(orbit_core::kubernetes::manager::ClusterSwitchOutcome {
                        healthy: false,
                        ..
                    }),
                ..
            },
        ) => {
            state.apply_event(event);
            reset_all_workspace_states_for_disconnect(resources);
        }
        ClusterBridgeEvent::OverviewLoaded {
            cluster_id,
            generation,
            summary,
        } => {
            resources
                .overview
                .apply_loaded(&cluster_id, generation, summary);
        }
        ClusterBridgeEvent::OverviewLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            resources
                .overview
                .apply_failed(&cluster_id, generation, message);
        }
        ClusterBridgeEvent::OverviewTelemetryLoaded {
            cluster_id,
            generation,
            telemetry,
        } => {
            resources
                .overview
                .apply_telemetry_loaded(&cluster_id, generation, telemetry);
        }
        ClusterBridgeEvent::OverviewTelemetryLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            resources
                .overview
                .apply_telemetry_failed(&cluster_id, generation, message);
        }
        ClusterBridgeEvent::NamespacesLoaded {
            cluster_id,
            generation,
            namespaces: loaded_namespaces,
        } => {
            let (applied, pruned) =
                resources
                    .namespaces
                    .apply_loaded(&cluster_id, generation, loaded_namespaces);
            if applied {
                resources
                    .namespaces_view
                    .reconcile_checked_rows(&resources.namespaces.namespaces);
            }
            for (view_id, pruned_selection) in pruned {
                commands.push(ClusterBridgeCommand::SaveNamespaceSelection {
                    cluster_id: cluster_id.clone(),
                    view_id,
                    namespaces: pruned_selection,
                });
            }
        }
        ClusterBridgeEvent::NamespacesLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            resources
                .namespaces
                .apply_failed(&cluster_id, generation, message);
        }
        ClusterBridgeEvent::DeploymentsLoaded {
            cluster_id,
            generation,
            deployments: loaded_deployments,
        } => {
            resources
                .deployments
                .apply_loaded(&cluster_id, generation, loaded_deployments);
        }
        ClusterBridgeEvent::DeploymentsLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            resources
                .deployments
                .apply_failed(&cluster_id, generation, message);
        }
        ClusterBridgeEvent::StatefulSetsLoaded {
            cluster_id,
            generation,
            statefulsets: loaded_statefulsets,
        } => {
            resources
                .statefulsets
                .apply_loaded(&cluster_id, generation, loaded_statefulsets);
        }
        ClusterBridgeEvent::StatefulSetsLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            resources
                .statefulsets
                .apply_failed(&cluster_id, generation, message);
        }
        ClusterBridgeEvent::DaemonSetsLoaded {
            cluster_id,
            generation,
            daemonsets: loaded_daemonsets,
        } => {
            resources
                .daemonsets
                .apply_loaded(&cluster_id, generation, loaded_daemonsets);
        }
        ClusterBridgeEvent::DaemonSetsLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            resources
                .daemonsets
                .apply_failed(&cluster_id, generation, message);
        }
        ClusterBridgeEvent::ReplicaSetsLoaded {
            cluster_id,
            generation,
            replicasets: loaded_replicasets,
        } => {
            resources
                .replicasets
                .apply_loaded(&cluster_id, generation, loaded_replicasets);
        }
        ClusterBridgeEvent::ReplicaSetsLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            resources
                .replicasets
                .apply_failed(&cluster_id, generation, message);
        }
        ClusterBridgeEvent::JobsLoaded {
            cluster_id,
            generation,
            jobs: loaded_jobs,
        } => {
            resources
                .jobs
                .apply_loaded(&cluster_id, generation, loaded_jobs);
        }
        ClusterBridgeEvent::JobsLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            resources
                .jobs
                .apply_failed(&cluster_id, generation, message);
        }
        ClusterBridgeEvent::CronJobsLoaded {
            cluster_id,
            generation,
            cronjobs: loaded_cronjobs,
        } => {
            resources
                .cronjobs
                .apply_loaded(&cluster_id, generation, loaded_cronjobs);
        }
        ClusterBridgeEvent::CronJobsLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            resources
                .cronjobs
                .apply_failed(&cluster_id, generation, message);
        }
        ClusterBridgeEvent::PodsLoaded {
            cluster_id,
            generation,
            pods: loaded_pods,
        } => {
            resources
                .pods
                .apply_loaded(&cluster_id, generation, loaded_pods);
        }
        ClusterBridgeEvent::PodsLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            resources
                .pods
                .apply_failed(&cluster_id, generation, message);
        }
        other @ ClusterBridgeEvent::ContextsLoaded { .. } => {
            state.apply_event(other);
        }
        ClusterBridgeEvent::NodesLoaded {
            cluster_id,
            generation,
            nodes: loaded_nodes,
        } => {
            resources
                .nodes
                .apply_loaded(&cluster_id, generation, loaded_nodes);
        }
        ClusterBridgeEvent::NodesLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            resources
                .nodes
                .apply_failed(&cluster_id, generation, message);
        }
        ClusterBridgeEvent::EventsLoaded {
            cluster_id,
            generation,
            events: loaded_events,
        } => {
            resources
                .events
                .apply_loaded(&cluster_id, generation, loaded_events);
        }
        ClusterBridgeEvent::EventsLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            resources
                .events
                .apply_failed(&cluster_id, generation, message);
        }
        ClusterBridgeEvent::CrdsLoaded {
            cluster_id,
            generation,
            crds,
        } => {
            resources.crds.apply_loaded(&cluster_id, generation, crds);
        }
        ClusterBridgeEvent::CrdsLoadFailed {
            cluster_id,
            generation,
            forbidden,
            message,
        } => {
            resources
                .crds
                .apply_failed(&cluster_id, generation, forbidden, message);
        }
        ClusterBridgeEvent::HelmReleasesLoaded {
            cluster_id,
            generation,
            releases,
        } => {
            resources
                .helm_releases
                .apply_loaded(&cluster_id, generation, releases);
        }
        ClusterBridgeEvent::HelmReleasesLoadFailed {
            cluster_id,
            generation,
            forbidden,
            message,
        } => {
            resources
                .helm_releases
                .apply_failed(&cluster_id, generation, forbidden, message);
        }
        ClusterBridgeEvent::HelmReleaseDetailLoaded { .. }
        | ClusterBridgeEvent::HelmReleaseDetailLoadFailed { .. } => {}
        ClusterBridgeEvent::DynamicResourcesLoaded {
            cluster_id,
            generation,
            spec,
            items,
        } => {
            resources
                .dynamic_resources
                .apply_loaded(&cluster_id, generation, &spec, items);
        }
        ClusterBridgeEvent::DynamicResourcesLoadFailed {
            cluster_id,
            generation,
            spec,
            forbidden,
            message,
        } => {
            resources.dynamic_resources.apply_failed(
                &cluster_id,
                generation,
                &spec,
                forbidden,
                message,
            );
        }
        ClusterBridgeEvent::ServicesLoaded {
            cluster_id,
            generation,
            services: loaded_services,
        } => {
            resources
                .services
                .apply_loaded(&cluster_id, generation, loaded_services);
        }
        ClusterBridgeEvent::ServicesLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            resources
                .services
                .apply_failed(&cluster_id, generation, message);
        }
        ClusterBridgeEvent::IngressesLoaded {
            cluster_id,
            generation,
            ingresses: loaded_ingresses,
        } => {
            resources
                .ingresses
                .apply_loaded(&cluster_id, generation, loaded_ingresses);
        }
        ClusterBridgeEvent::IngressesLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            resources
                .ingresses
                .apply_failed(&cluster_id, generation, message);
        }
        ClusterBridgeEvent::ConfigMapsLoaded {
            cluster_id,
            generation,
            configmaps: loaded_configmaps,
        } => {
            resources
                .configmaps
                .apply_loaded(&cluster_id, generation, loaded_configmaps);
        }
        ClusterBridgeEvent::ConfigMapsLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            resources
                .configmaps
                .apply_failed(&cluster_id, generation, message);
        }
        ClusterBridgeEvent::SecretsLoaded {
            cluster_id,
            generation,
            secrets: loaded_secrets,
        } => {
            resources
                .secrets
                .apply_loaded(&cluster_id, generation, loaded_secrets);
        }
        ClusterBridgeEvent::SecretsLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            resources
                .secrets
                .apply_failed(&cluster_id, generation, message);
        }
        ClusterBridgeEvent::WorkloadsOverviewLoaded {
            cluster_id,
            generation,
            snapshot,
        } => {
            resources
                .workloads_overview
                .apply_loaded(&cluster_id, generation, snapshot);
        }
        ClusterBridgeEvent::WorkloadsOverviewLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            resources
                .workloads_overview
                .apply_failed(&cluster_id, generation, message);
        }
        ClusterBridgeEvent::PersistentVolumesLoaded {
            cluster_id,
            generation,
            persistent_volumes: loaded_pvs,
        } => {
            resources
                .persistent_volumes
                .apply_loaded(&cluster_id, generation, loaded_pvs);
        }
        ClusterBridgeEvent::PersistentVolumesLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            resources
                .persistent_volumes
                .apply_failed(&cluster_id, generation, message);
        }
        ClusterBridgeEvent::PersistentVolumeClaimsLoaded {
            cluster_id,
            generation,
            persistent_volume_claims: loaded_pvcs,
        } => {
            resources
                .persistent_volume_claims
                .apply_loaded(&cluster_id, generation, loaded_pvcs);
        }
        ClusterBridgeEvent::PersistentVolumeClaimsLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            resources
                .persistent_volume_claims
                .apply_failed(&cluster_id, generation, message);
        }
        ClusterBridgeEvent::NetworkPoliciesLoaded {
            cluster_id,
            generation,
            network_policies: loaded_network_policies,
        } => {
            resources.network_policies.apply_loaded(
                &cluster_id,
                generation,
                loaded_network_policies,
            );
        }
        ClusterBridgeEvent::NetworkPoliciesLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            resources
                .network_policies
                .apply_failed(&cluster_id, generation, message);
        }
        ClusterBridgeEvent::StorageOverviewLoaded {
            cluster_id,
            generation,
            snapshot,
        } => {
            resources
                .storage_overview
                .apply_loaded(&cluster_id, generation, snapshot);
        }
        ClusterBridgeEvent::StorageOverviewLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            resources
                .storage_overview
                .apply_failed(&cluster_id, generation, message);
        }
        ClusterBridgeEvent::PodSecurityLoaded {
            cluster_id,
            generation,
            policies,
        } => {
            resources
                .pod_security
                .apply_loaded(&cluster_id, generation, policies);
        }
        ClusterBridgeEvent::PodSecurityLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            resources
                .pod_security
                .apply_failed(&cluster_id, generation, message);
        }
        ClusterBridgeEvent::ResourceQuotasLoaded {
            cluster_id,
            generation,
            policies,
        } => {
            resources
                .resource_quotas
                .apply_loaded(&cluster_id, generation, policies);
        }
        ClusterBridgeEvent::ResourceQuotasLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            resources
                .resource_quotas
                .apply_failed(&cluster_id, generation, message);
        }
        other @ (ClusterBridgeEvent::HpasLoaded { .. }
        | ClusterBridgeEvent::HpasLoadFailed { .. }
        | ClusterBridgeEvent::StorageClassesLoaded { .. }
        | ClusterBridgeEvent::StorageClassesLoadFailed { .. }
        | ClusterBridgeEvent::SecurityOverviewLoaded { .. }
        | ClusterBridgeEvent::SecurityOverviewLoadFailed { .. }
        | ClusterBridgeEvent::AdmissionWebhooksLoaded { .. }
        | ClusterBridgeEvent::AdmissionWebhooksLoadFailed { .. }
        | ClusterBridgeEvent::ServiceAccountsLoaded { .. }
        | ClusterBridgeEvent::ServiceAccountsLoadFailed { .. }
        | ClusterBridgeEvent::RolesLoaded { .. }
        | ClusterBridgeEvent::RolesLoadFailed { .. }
        | ClusterBridgeEvent::RoleBindingsLoaded { .. }
        | ClusterBridgeEvent::RoleBindingsLoadFailed { .. }
        | ClusterBridgeEvent::ClusterRolesLoaded { .. }
        | ClusterBridgeEvent::ClusterRolesLoadFailed { .. }
        | ClusterBridgeEvent::ClusterRoleBindingsLoaded { .. }
        | ClusterBridgeEvent::ClusterRoleBindingsLoadFailed { .. }) => {
            resources.list_views.apply_event(&other);
        }
        ClusterBridgeEvent::ResourceWatchUpdated {
            cluster_id,
            generation,
            payload,
        } => {
            let (_outcome, follow_ups) = apply_resource_watch_update(
                resources,
                &cluster_id,
                generation,
                payload,
                sidebar.active_view,
                None,
            );
            commands.extend(follow_ups);
        }
        ClusterBridgeEvent::ResourceYamlLoaded { .. }
        | ClusterBridgeEvent::ResourceYamlLoadFailed { .. }
        | ClusterBridgeEvent::ResourceForEditLoaded { .. }
        | ClusterBridgeEvent::ResourceForEditLoadFailed { .. }
        | ClusterBridgeEvent::ResourceApplied { .. }
        | ClusterBridgeEvent::ResourceApplyFailed { .. }
        | ClusterBridgeEvent::ResourceCreated { .. }
        | ClusterBridgeEvent::ResourceCreateFailed { .. }
        | ClusterBridgeEvent::DryRunPreviewReady { .. }
        | ClusterBridgeEvent::DryRunPreviewFailed { .. }
        | ClusterBridgeEvent::AddClusterFailed { .. }
        | ClusterBridgeEvent::ClusterEditDetailsLoaded { .. }
        | ClusterBridgeEvent::ClusterEditDetailsFailed { .. }
        | ClusterBridgeEvent::ClusterUpdateFailed { .. }
        | ClusterBridgeEvent::SettingsSaved { .. }
        | ClusterBridgeEvent::AutostartStatusUpdated { .. }
        | ClusterBridgeEvent::SettingsSaveFailed { .. }
        | ClusterBridgeEvent::WorkloadActionSucceeded { .. }
        | ClusterBridgeEvent::WorkloadActionFailed { .. }
        | ClusterBridgeEvent::BulkWorkloadActionCompleted { .. }
        | ClusterBridgeEvent::LogTargetsResolved { .. }
        | ClusterBridgeEvent::LogLinesReceived { .. }
        | ClusterBridgeEvent::LogLinesBatch { .. }
        | ClusterBridgeEvent::LogStreamStatus { .. }
        | ClusterBridgeEvent::LogStreamConnected { .. }
        | ClusterBridgeEvent::LogStreamEnded { .. }
        | ClusterBridgeEvent::PortForwardsLoaded { .. }
        | ClusterBridgeEvent::PortForwardStarted { .. }
        | ClusterBridgeEvent::PortForwardStopped { .. }
        | ClusterBridgeEvent::PortForwardsCleared { .. }
        | ClusterBridgeEvent::PortForwardFailed { .. }
        | ClusterBridgeEvent::AppUpdateDownloading { .. }
        | ClusterBridgeEvent::AppUpdateReady { .. }
        | ClusterBridgeEvent::AppUpdateUpToDate { .. }
        | ClusterBridgeEvent::AppUpdateCheckFailed { .. }
        | ClusterBridgeEvent::AppUpdateApplied
        | ClusterBridgeEvent::AppUpdateApplyFailed { .. }
        | ClusterBridgeEvent::ReleaseNotesLoaded { .. }
        | ClusterBridgeEvent::RolloutHistoryLoaded { .. }
        | ClusterBridgeEvent::RolloutHistoryLoadFailed { .. }
        | ClusterBridgeEvent::ResourceEventsLoaded { .. }
        | ClusterBridgeEvent::ResourceEventsLoadFailed { .. }
        | ClusterBridgeEvent::ResourceContextLoaded { .. }
        | ClusterBridgeEvent::ResourceContextLoadFailed { .. }
        | ClusterBridgeEvent::TerminalStarted { .. }
        | ClusterBridgeEvent::TerminalOutput { .. }
        | ClusterBridgeEvent::TerminalClosed { .. }
        | ClusterBridgeEvent::TerminalError { .. }
        | ClusterBridgeEvent::NodeDrainProgress { .. }
        | ClusterBridgeEvent::NodeDrainFinished { .. } => {}
        ClusterBridgeEvent::ClusterAdded { .. }
        | ClusterBridgeEvent::ClusterUpdated(_)
        | ClusterBridgeEvent::KubeconfigLiveSynced { .. } => {
            state.apply_event(event);
        }
    }
    commands
}

pub type PortForwardEventOutcome = (Vec<ClusterBridgeCommand>, Option<(u64, ActionToastKind)>);

pub fn apply_port_forward_event(
    port_forwards: &mut PortForwardsState,
    modal: &mut Option<PortForwardModalState>,
    toast: &mut ActionToastState,
    event: &ClusterBridgeEvent,
) -> Option<PortForwardEventOutcome> {
    match event {
        ClusterBridgeEvent::ClusterConnected { outcome, .. }
        | ClusterBridgeEvent::ClusterAdded {
            switch_outcome: Some(outcome),
            ..
        }
        | ClusterBridgeEvent::ClusterUpdated(
            orbit_core::kubernetes::kubeconfig_import::UpdateClusterOutcome {
                reconnected: true,
                switch_outcome: Some(outcome),
                ..
            },
        ) => {
            *modal = None;
            if outcome.healthy {
                let cmd = port_forwards.begin_load_for_cluster(&outcome.context_name);
                Some((vec![cmd], None))
            } else {
                port_forwards.reset_for_disconnected();
                Some((Vec::new(), None))
            }
        }
        ClusterBridgeEvent::ClusterDisconnected { .. }
        | ClusterBridgeEvent::ClusterUnreachable { .. }
        | ClusterBridgeEvent::ConnectionError { .. } => {
            port_forwards.reset_for_disconnected();
            *modal = None;
            Some((Vec::new(), None))
        }
        ClusterBridgeEvent::PortForwardsLoaded {
            cluster_id,
            generation,
            port_forwards: loaded,
        } => {
            port_forwards.apply_loaded(cluster_id, *generation, loaded.clone());
            Some((Vec::new(), None))
        }
        ClusterBridgeEvent::PortForwardStarted {
            cluster_id,
            port_forward,
        } => {
            if !port_forwards.apply_started(cluster_id, port_forward.clone()) {
                return Some((Vec::new(), None));
            }
            if let Some(m) = modal.as_ref()
                && m.cluster_id == *cluster_id
                && m.namespace == port_forward.namespace
                && m.kind.eq_ignore_ascii_case(&port_forward.kind)
                && m.name == port_forward.name
                && m.parsed_local_port() == Some(port_forward.local_port)
            {
                *modal = None;
            }
            let toast_id = toast.show_success(
                "Port Forward Active",
                format!(
                    "Forwarding 127.0.0.1:{} -> {}/{}:{}",
                    port_forward.local_port,
                    port_forward.kind,
                    port_forward.name,
                    port_forward.remote_port
                ),
            );
            Some((Vec::new(), Some((toast_id, ActionToastKind::Success))))
        }
        ClusterBridgeEvent::PortForwardStopped { cluster_id, id } => {
            port_forwards.apply_stopped(cluster_id, id);
            Some((Vec::new(), None))
        }
        ClusterBridgeEvent::PortForwardsCleared { cluster_id } => {
            port_forwards.apply_cleared(cluster_id);
            let toast_id =
                toast.show_success("Port Forwards Stopped", "Stopped all active port forwards");
            Some((Vec::new(), Some((toast_id, ActionToastKind::Success))))
        }
        ClusterBridgeEvent::PortForwardFailed {
            cluster_id,
            id,
            message,
        } => {
            port_forwards.apply_failed(cluster_id, id.as_deref(), message.clone());
            if let Some(m) = modal.as_mut()
                && m.cluster_id == *cluster_id
            {
                m.submitting = false;
                m.error = Some(message.clone());
            }
            let toast_id = toast.show_error("Port Forward Failed", message.clone());
            Some((Vec::new(), Some((toast_id, ActionToastKind::Error))))
        }
        _ => None,
    }
}

pub fn open_logs_tab_in_state(
    tabs: &mut WorkspaceTabsState,
    log_tabs: &mut HashMap<LogsTabTarget, views::logs::LogViewerState>,
    next_stream_id: &mut u64,
    cluster_id: Option<&str>,
    kind: &str,
    namespace: &str,
    name: &str,
) -> Option<ClusterBridgeCommand> {
    let target = LogsTabTarget {
        kind: kind.to_string(),
        namespace: namespace.to_string(),
        name: name.to_string(),
    };
    let is_new = tabs.open_logs_tab(target.clone());
    if !is_new && log_tabs.contains_key(&target) {
        return None;
    }
    let stream_id = *next_stream_id;
    *next_stream_id = next_stream_id.saturating_add(1);
    let viewer = views::logs::LogViewerState::new(target.clone(), stream_id);
    let tail_lines = viewer.tail_lines;
    let include_unavailable_pods = viewer.include_unavailable_pods;
    log_tabs.insert(target.clone(), viewer);

    let cluster_id = cluster_id?.to_string();
    Some(ClusterBridgeCommand::StartLogStream {
        cluster_id,
        stream_id,
        namespace: target.namespace,
        workload_kind: target.kind,
        workload_name: target.name,
        pod_filter: None,
        container_filter: None,
        tail_lines,
        since_seconds: None,
        previous: false,
        include_unavailable_pods,
    })
}

pub fn cleanup_closed_log_tabs_in_state(
    log_tabs: &mut HashMap<LogsTabTarget, views::logs::LogViewerState>,
    closed: Vec<LogsTabTarget>,
) -> Vec<ClusterBridgeCommand> {
    closed
        .into_iter()
        .filter_map(|target| {
            log_tabs
                .remove(&target)
                .map(|state| ClusterBridgeCommand::StopLogStream {
                    stream_id: state.stream_id,
                })
        })
        .collect()
}

pub fn clear_all_log_tabs_in_state(
    tabs: &mut WorkspaceTabsState,
    log_tabs: &mut HashMap<LogsTabTarget, views::logs::LogViewerState>,
) -> Vec<ClusterBridgeCommand> {
    tabs.strip_ephemeral_tabs();
    log_tabs
        .drain()
        .map(|(_, state)| ClusterBridgeCommand::StopLogStream {
            stream_id: state.stream_id,
        })
        .collect()
}

pub fn open_edit_tab_in_state(
    tabs: &mut WorkspaceTabsState,
    edit_tabs: &mut HashMap<EditTabTarget, views::edit::EditTabEntry>,
    next_request_id: &mut u64,
    cluster_id: Option<&str>,
    kind: &str,
    namespace: Option<&str>,
    name: &str,
) -> Option<ClusterBridgeCommand> {
    let normalized_ns = namespace
        .map(str::trim)
        .filter(|ns| !ns.is_empty())
        .map(str::to_string);
    let target = EditTabTarget::new_edit(kind, normalized_ns.clone(), name);
    let is_new = tabs.open_edit_tab(target.clone());
    if !is_new && edit_tabs.contains_key(&target) {
        return None;
    }
    let request_id = *next_request_id;
    *next_request_id = next_request_id.saturating_add(1);
    edit_tabs.insert(
        target.clone(),
        views::edit::EditTabEntry::new(target.clone(), request_id),
    );
    let cluster_id = cluster_id?.to_string();
    Some(ClusterBridgeCommand::LoadResourceForEdit {
        cluster_id,
        request_id,
        kind: target.kind,
        namespace: normalized_ns,
        name: target.name,
    })
}

pub fn open_clone_tab_in_state(
    tabs: &mut WorkspaceTabsState,
    edit_tabs: &mut HashMap<EditTabTarget, views::edit::EditTabEntry>,
    next_request_id: &mut u64,
    cluster_id: Option<&str>,
    kind: &str,
    namespace: Option<&str>,
    name: &str,
) -> Option<ClusterBridgeCommand> {
    if !orbit_core::kubernetes::raw::is_creatable_resource_kind(kind) {
        return None;
    }
    let normalized_ns = namespace
        .map(str::trim)
        .filter(|ns| !ns.is_empty())
        .map(str::to_string);
    let target = EditTabTarget::new_clone(kind, normalized_ns.clone(), name);
    let is_new = tabs.open_edit_tab(target.clone());
    if !is_new && edit_tabs.contains_key(&target) {
        return None;
    }
    let request_id = *next_request_id;
    *next_request_id = next_request_id.saturating_add(1);
    edit_tabs.insert(
        target.clone(),
        views::edit::EditTabEntry::new_clone_loading(target.clone(), request_id),
    );
    let cluster_id = cluster_id?.to_string();
    Some(ClusterBridgeCommand::LoadResourceForEdit {
        cluster_id,
        request_id,
        kind: target.kind,
        namespace: normalized_ns,
        name: target.name,
    })
}

pub fn open_create_tab_in_state(
    tabs: &mut WorkspaceTabsState,
    edit_tabs: &mut HashMap<EditTabTarget, views::edit::EditTabEntry>,
    kind: &str,
    default_namespace: Option<&str>,
) -> bool {
    let Some(manifest) =
        orbit_core::kubernetes::edit_forms::default_resource_manifest(kind, default_namespace)
    else {
        return false;
    };
    let normalized_ns = manifest
        .get("metadata")
        .and_then(|m| m.get("namespace"))
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|ns| !ns.is_empty())
        .map(str::to_string);
    let target = EditTabTarget::new_create(kind, normalized_ns);
    let is_new = tabs.open_edit_tab(target.clone());
    if is_new || !edit_tabs.contains_key(&target) {
        edit_tabs.insert(
            target.clone(),
            views::edit::EditTabEntry::new_create(target, manifest),
        );
    }
    true
}

pub fn cleanup_closed_edit_tabs_in_state(
    edit_tabs: &mut HashMap<EditTabTarget, views::edit::EditTabEntry>,
    closed: Vec<EditTabTarget>,
) {
    for target in closed {
        edit_tabs.remove(&target);
    }
}

pub fn clear_all_edit_tabs_in_state(
    tabs: &mut WorkspaceTabsState,
    edit_tabs: &mut HashMap<EditTabTarget, views::edit::EditTabEntry>,
) {
    tabs.strip_ephemeral_tabs();
    edit_tabs.clear();
}

pub fn dirty_edit_tabs_for_close_action(
    tabs: &WorkspaceTabsState,
    edit_tabs: &HashMap<EditTabTarget, views::edit::EditTabEntry>,
    action: &views::edit::PendingCloseTabsAction,
) -> Vec<EditTabTarget> {
    let affected = match action {
        views::edit::PendingCloseTabsAction::CloseSingle(tab) => tab
            .as_edit()
            .cloned()
            .into_iter()
            .collect::<Vec<EditTabTarget>>(),
        views::edit::PendingCloseTabsAction::CloseOthers(keep) => {
            tabs.tabs_closed_by_close_others(keep)
        }
        views::edit::PendingCloseTabsAction::CloseRight(anchor) => {
            tabs.tabs_closed_by_close_right(anchor)
        }
        views::edit::PendingCloseTabsAction::CloseSubset(targets) => targets
            .iter()
            .filter_map(|tab| tab.as_edit().cloned())
            .collect(),
        views::edit::PendingCloseTabsAction::CloseAll => tabs.all_open_edit_tabs(),
    };
    affected
        .into_iter()
        .filter(|target| {
            edit_tabs
                .get(target)
                .is_some_and(|entry| entry.session.is_dirty())
        })
        .collect()
}

pub fn build_unsaved_changes_confirm_dialog(
    cluster_name: &str,
    dirty_targets: &[EditTabTarget],
) -> ConfirmDialogState {
    let (kind, namespace, name, description) = if dirty_targets.len() == 1 {
        let t = &dirty_targets[0];
        (
            t.kind.clone(),
            t.namespace.clone().unwrap_or_default(),
            t.name.clone(),
            format!(
                "You have unsaved edits for {} '{}'. Closing this tab will discard your changes.",
                t.kind, t.name
            ),
        )
    } else {
        (
            "Resources".to_string(),
            String::new(),
            format!("{} unsaved tabs", dirty_targets.len()),
            format!(
                "You have unsaved edits in {} open edit tabs. Closing them will discard all unsaved changes.",
                dirty_targets.len()
            ),
        )
    };

    ConfirmDialogState::new(ConfirmDialogSpec {
        cluster_name: cluster_name.to_string(),
        kind,
        namespace,
        name,
        title: "Unsaved Changes".to_string(),
        description,
        submit_label: "Discard Changes".to_string(),
        submitting_label: "Discarding...".to_string(),
        icon: lucide_icons::Icon::AlertTriangle,
        destructive: true,
        requires_typed_confirmation: false,
    })
}

pub fn build_stop_all_port_forwards_confirm_dialog(
    cluster_name: &str,
    active_count: usize,
) -> ConfirmDialogState {
    let tunnel_summary = if active_count == 1 {
        "1 active tunnel".to_string()
    } else {
        format!("{active_count} active tunnels")
    };

    ConfirmDialogState::new(ConfirmDialogSpec {
        cluster_name: cluster_name.to_string(),
        kind: "Port Forwards".to_string(),
        namespace: String::new(),
        name: tunnel_summary.clone(),
        title: "Stop All Port Forwards".to_string(),
        description: format!(
            "Stops {tunnel_summary} on this cluster and disconnects any local clients using them."
        ),
        submit_label: "Stop All".to_string(),
        submitting_label: "Stopping...".to_string(),
        icon: lucide_icons::Icon::Unplug,
        destructive: true,
        requires_typed_confirmation: false,
    })
}

fn refresh_commands_for_resource_kind(
    resources: &mut WorkspaceResourcesState,
    kind: &str,
) -> Vec<ClusterBridgeCommand> {
    let mut cmds = Vec::new();
    match kind {
        "Deployment" => {
            if let Some(cmd) = resources.deployments.begin_refresh() {
                cmds.push(cmd);
            }
        }
        "StatefulSet" => {
            if let Some(cmd) = resources.statefulsets.begin_refresh() {
                cmds.push(cmd);
            }
        }
        "DaemonSet" => {
            if let Some(cmd) = resources.daemonsets.begin_refresh() {
                cmds.push(cmd);
            }
        }
        "ReplicaSet" => {
            if let Some(cmd) = resources.replicasets.begin_refresh() {
                cmds.push(cmd);
            }
        }
        "Job" => {
            if let Some(cmd) = resources.jobs.begin_refresh() {
                cmds.push(cmd);
            }
        }
        "CronJob" => {
            if let Some(cmd) = resources.cronjobs.begin_refresh() {
                cmds.push(cmd);
            }
        }
        "Pod" => {
            if let Some(cmd) = resources.pods.begin_refresh() {
                cmds.push(cmd);
            }
        }
        "HorizontalPodAutoscaler" => {
            if let Some(cmd) = resources.list_views.hpas.begin_refresh() {
                cmds.push(cmd);
            }
        }
        "Service" => {
            if let Some(cmd) = resources.services.begin_refresh() {
                cmds.push(cmd);
            }
        }
        "Ingress" => {
            if let Some(cmd) = resources.ingresses.begin_refresh() {
                cmds.push(cmd);
            }
        }
        "ConfigMap" => {
            if let Some(cmd) = resources.configmaps.begin_refresh() {
                cmds.push(cmd);
            }
        }
        "Secret" => {
            if let Some(cmd) = resources.secrets.begin_refresh() {
                cmds.push(cmd);
            }
        }
        "PersistentVolume" => {
            if let Some(cmd) = resources.persistent_volumes.begin_refresh() {
                cmds.push(cmd);
            }
        }
        "PersistentVolumeClaim" => {
            if let Some(cmd) = resources.persistent_volume_claims.begin_refresh() {
                cmds.push(cmd);
            }
        }
        "StorageClass" => {
            if let Some(cmd) = resources.list_views.storage_classes.begin_refresh() {
                cmds.push(cmd);
            }
        }
        "NetworkPolicy" => {
            if let Some(cmd) = resources.network_policies.begin_refresh() {
                cmds.push(cmd);
            }
            if let Some(cmd) = resources.list_views.security_overview.begin_refresh() {
                cmds.push(cmd);
            }
        }
        "ResourceQuota" | "LimitRange" => {
            if let Some(cmd) = resources.resource_quotas.begin_refresh() {
                cmds.push(cmd);
            }
            if let Some(cmd) = resources.list_views.security_overview.begin_refresh() {
                cmds.push(cmd);
            }
        }
        "ValidatingWebhookConfiguration" | "MutatingWebhookConfiguration" => {
            if let Some(cmd) = resources.list_views.admission_webhooks.begin_refresh() {
                cmds.push(cmd);
            }
            if let Some(cmd) = resources.list_views.security_overview.begin_refresh() {
                cmds.push(cmd);
            }
        }
        "Namespace" => {
            if let Some(cmd) = resources.namespaces.begin_refresh() {
                cmds.push(cmd);
            }
            if let Some(cmd) = resources.pod_security.begin_refresh() {
                cmds.push(cmd);
            }
        }
        "Node" => {
            if let Some(cmd) = resources.nodes.begin_refresh() {
                cmds.push(cmd);
            }
        }
        "ServiceAccount" => {
            if let Some(cmd) = resources.list_views.service_accounts.begin_refresh() {
                cmds.push(cmd);
            }
        }
        "Role" => {
            if let Some(cmd) = resources.list_views.roles.begin_refresh() {
                cmds.push(cmd);
            }
        }
        "RoleBinding" => {
            if let Some(cmd) = resources.list_views.role_bindings.begin_refresh() {
                cmds.push(cmd);
            }
        }
        "ClusterRole" => {
            if let Some(cmd) = resources.list_views.cluster_roles.begin_refresh() {
                cmds.push(cmd);
            }
        }
        "ClusterRoleBinding" => {
            if let Some(cmd) = resources.list_views.cluster_role_bindings.begin_refresh() {
                cmds.push(cmd);
            }
        }
        _ => {}
    }
    cmds
}

pub type EditBridgeEventOutcome = (Option<(u64, ActionToastKind)>, Vec<ClusterBridgeCommand>);

pub fn apply_edit_bridge_event(
    tabs: &mut WorkspaceTabsState,
    edit_tabs: &mut HashMap<EditTabTarget, views::edit::EditTabEntry>,
    resources: &mut WorkspaceResourcesState,
    drawer: &mut ResourceDrawerState,
    toast: &mut ActionToastState,
    active_cluster_id: Option<&str>,
    event: &ClusterBridgeEvent,
) -> Option<EditBridgeEventOutcome> {
    match event {
        ClusterBridgeEvent::ResourceForEditLoaded {
            cluster_id,
            request_id,
            kind,
            namespace,
            name,
            raw_json,
            yaml,
        } => {
            if active_cluster_id != Some(cluster_id.as_str()) {
                return None;
            }
            let target = EditTabTarget::new_edit(kind.clone(), namespace.clone(), name.clone());
            let applied = edit_tabs.get_mut(&target).is_some_and(|entry| {
                entry
                    .session
                    .apply_loaded(*request_id, raw_json.clone(), yaml.clone())
            });
            if !applied
                && let Some(entry) = edit_tabs
                    .values_mut()
                    .find(|entry| entry.session.load_request_id == *request_id)
            {
                if entry.session.is_create() {
                    entry
                        .session
                        .apply_cloned_loaded(*request_id, raw_json.clone());
                } else {
                    entry
                        .session
                        .apply_loaded(*request_id, raw_json.clone(), yaml.clone());
                }
            }
            Some((None, Vec::new()))
        }
        ClusterBridgeEvent::ResourceForEditLoadFailed {
            cluster_id,
            request_id,
            kind,
            namespace,
            name,
            message,
        } => {
            if active_cluster_id != Some(cluster_id.as_str()) {
                return None;
            }
            let target = EditTabTarget::new_edit(kind.clone(), namespace.clone(), name.clone());
            let applied = edit_tabs.get_mut(&target).is_some_and(|entry| {
                entry
                    .session
                    .apply_load_failed(*request_id, message.clone())
            });
            if !applied
                && let Some(entry) = edit_tabs
                    .values_mut()
                    .find(|entry| entry.session.load_request_id == *request_id)
            {
                entry
                    .session
                    .apply_load_failed(*request_id, message.clone());
            }
            Some((None, Vec::new()))
        }
        ClusterBridgeEvent::ResourceApplied {
            cluster_id,
            request_id,
            kind,
            namespace,
            name,
            raw_json,
            yaml,
            message,
        } => {
            if active_cluster_id != Some(cluster_id.as_str()) {
                return None;
            }
            let target = EditTabTarget::new_edit(kind.clone(), namespace.clone(), name.clone());
            let applied = edit_tabs.get_mut(&target).is_some_and(|entry| {
                entry
                    .session
                    .apply_saved(*request_id, raw_json.clone(), yaml.clone())
            });
            if !applied
                && let Some(entry) = edit_tabs
                    .values_mut()
                    .find(|entry| entry.session.save_request_id == Some(*request_id))
            {
                entry
                    .session
                    .apply_saved(*request_id, raw_json.clone(), yaml.clone());
            }
            let toast_id = toast.show_success(format!("Updated {kind}"), message.clone());
            let mut cmds = refresh_commands_for_resource_kind(resources, kind);
            if drawer.is_open
                && let Some(drawer_target) = drawer.target.as_ref()
                && drawer_target.kind() == kind.as_str()
                && drawer_target.namespace() == namespace.as_deref()
                && drawer_target.name() == name.as_str()
                && let Some(reload_cmd) = drawer.retry_yaml(active_cluster_id)
            {
                cmds.push(reload_cmd);
            }
            Some((Some((toast_id, ActionToastKind::Success)), cmds))
        }
        ClusterBridgeEvent::ResourceApplyFailed {
            cluster_id,
            request_id,
            kind,
            namespace,
            name,
            message,
            is_conflict,
        } => {
            if active_cluster_id != Some(cluster_id.as_str()) {
                return None;
            }
            let target = EditTabTarget::new_edit(kind.clone(), namespace.clone(), name.clone());
            let applied = edit_tabs.get_mut(&target).is_some_and(|entry| {
                entry
                    .session
                    .apply_save_failed(*request_id, message.clone(), *is_conflict)
            });
            if !applied
                && let Some(entry) = edit_tabs
                    .values_mut()
                    .find(|entry| entry.session.save_request_id == Some(*request_id))
            {
                entry
                    .session
                    .apply_save_failed(*request_id, message.clone(), *is_conflict);
            }
            let title = if *is_conflict {
                format!("Conflict Updating {kind}")
            } else {
                format!("Update {kind} Failed")
            };
            let toast_id = toast.show_error(title, message.clone());
            Some((Some((toast_id, ActionToastKind::Error)), Vec::new()))
        }
        ClusterBridgeEvent::ResourceCreated {
            cluster_id,
            request_id,
            kind,
            namespace,
            name,
            raw_json,
            yaml,
            message,
        } => {
            if active_cluster_id != Some(cluster_id.as_str()) {
                return None;
            }
            let matching_create_target = edit_tabs
                .iter()
                .find(|(_, entry)| {
                    entry.session.is_create() && entry.session.save_request_id == Some(*request_id)
                })
                .map(|(target, _)| target.clone());
            if let Some(create_target) = matching_create_target
                && let Some(mut entry) = edit_tabs.remove(&create_target)
            {
                let edit_target =
                    EditTabTarget::new_edit(kind.clone(), namespace.clone(), name.clone());
                entry.session.target = edit_target.clone();
                entry
                    .session
                    .apply_saved(*request_id, raw_json.clone(), yaml.clone());
                entry.entities = None;
                edit_tabs.insert(edit_target.clone(), entry);
                tabs.replace_edit_tab(&create_target, edit_target);
            }
            let toast_id = toast.show_success(format!("Created {kind}"), message.clone());
            let cmds = refresh_commands_for_resource_kind(resources, kind);
            Some((Some((toast_id, ActionToastKind::Success)), cmds))
        }
        ClusterBridgeEvent::ResourceCreateFailed {
            cluster_id,
            request_id,
            kind,
            message,
            ..
        } => {
            if active_cluster_id != Some(cluster_id.as_str()) {
                return None;
            }
            if let Some(entry) = edit_tabs.values_mut().find(|entry| {
                entry.session.is_create() && entry.session.save_request_id == Some(*request_id)
            }) {
                entry
                    .session
                    .apply_save_failed(*request_id, message.clone(), false);
            }
            let toast_id = toast.show_error(format!("Create {kind} Failed"), message.clone());
            Some((Some((toast_id, ActionToastKind::Error)), Vec::new()))
        }
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LogBridgeApplyOutcome {
    pub updated_target: Option<LogsTabTarget>,
    pub is_streaming_lines: bool,
}

pub fn apply_log_bridge_event(
    log_tabs: &mut HashMap<LogsTabTarget, views::logs::LogViewerState>,
    active_cluster_id: Option<&str>,
    event: &ClusterBridgeEvent,
) -> LogBridgeApplyOutcome {
    match event {
        ClusterBridgeEvent::LogTargetsResolved {
            cluster_id,
            stream_id,
            pods,
            excluded_unavailable_count,
            ..
        } => {
            if active_cluster_id != Some(cluster_id.as_str()) {
                return LogBridgeApplyOutcome::default();
            }
            if let Some((target, state)) =
                log_tabs.iter_mut().find(|(_, s)| s.stream_id == *stream_id)
            {
                state.pods = pods.clone();
                state.excluded_unavailable_count = *excluded_unavailable_count;
                return LogBridgeApplyOutcome {
                    updated_target: Some(target.clone()),
                    is_streaming_lines: false,
                };
            }
        }
        ClusterBridgeEvent::LogLinesReceived {
            cluster_id,
            stream_id,
            pod,
            container,
            lines,
        } => {
            if active_cluster_id != Some(cluster_id.as_str()) {
                return LogBridgeApplyOutcome::default();
            }
            if let Some((target, state)) =
                log_tabs.iter_mut().find(|(_, s)| s.stream_id == *stream_id)
            {
                state.push_lines(pod, container, lines.clone());
                return LogBridgeApplyOutcome {
                    updated_target: Some(target.clone()),
                    is_streaming_lines: true,
                };
            }
        }
        ClusterBridgeEvent::LogLinesBatch {
            cluster_id,
            stream_id,
            chunks,
        } => {
            if active_cluster_id != Some(cluster_id.as_str()) {
                return LogBridgeApplyOutcome::default();
            }
            if let Some((target, state)) =
                log_tabs.iter_mut().find(|(_, s)| s.stream_id == *stream_id)
            {
                state.push_chunks(chunks.clone());
                return LogBridgeApplyOutcome {
                    updated_target: Some(target.clone()),
                    is_streaming_lines: true,
                };
            }
        }
        ClusterBridgeEvent::LogStreamStatus {
            cluster_id,
            stream_id,
            message,
            is_error,
        } => {
            if active_cluster_id != Some(cluster_id.as_str()) {
                return LogBridgeApplyOutcome::default();
            }
            if let Some((target, state)) =
                log_tabs.iter_mut().find(|(_, s)| s.stream_id == *stream_id)
            {
                if state.status_is_error && !*is_error {
                    return LogBridgeApplyOutcome::default();
                }
                state.status_message = Some(message.clone());
                state.status_is_error = *is_error;
                return LogBridgeApplyOutcome {
                    updated_target: Some(target.clone()),
                    is_streaming_lines: false,
                };
            }
        }
        ClusterBridgeEvent::LogStreamConnected {
            cluster_id,
            stream_id,
        } => {
            if active_cluster_id != Some(cluster_id.as_str()) {
                return LogBridgeApplyOutcome::default();
            }
            if let Some((target, state)) =
                log_tabs.iter_mut().find(|(_, s)| s.stream_id == *stream_id)
            {
                state.status_message = None;
                state.status_is_error = false;
                state.is_streaming = true;
                return LogBridgeApplyOutcome {
                    updated_target: Some(target.clone()),
                    is_streaming_lines: false,
                };
            }
        }
        ClusterBridgeEvent::LogStreamEnded {
            cluster_id,
            stream_id,
        } => {
            if active_cluster_id != Some(cluster_id.as_str()) {
                return LogBridgeApplyOutcome::default();
            }
            if let Some((target, state)) =
                log_tabs.iter_mut().find(|(_, s)| s.stream_id == *stream_id)
            {
                state.is_streaming = false;
                return LogBridgeApplyOutcome {
                    updated_target: Some(target.clone()),
                    is_streaming_lines: false,
                };
            }
        }
        _ => {}
    }
    LogBridgeApplyOutcome::default()
}

pub fn apply_add_cluster_modal_event(modal: &mut AddClusterModalState, event: &ClusterBridgeEvent) {
    match event {
        ClusterBridgeEvent::ClusterAdded { .. } => {
            modal.close();
        }
        ClusterBridgeEvent::AddClusterFailed { message } => {
            modal.is_submitting = false;
            modal.submit_error = Some(message.clone());
        }
        _ => {}
    }
}

pub fn apply_edit_cluster_modal_event(
    modal: &mut EditClusterModalState,
    event: &ClusterBridgeEvent,
) -> bool {
    match event {
        ClusterBridgeEvent::ClusterEditDetailsLoaded { details } => modal.apply_details(details),
        ClusterBridgeEvent::ClusterEditDetailsFailed {
            cluster_id,
            message,
        } => modal.apply_details_failed(cluster_id, message),
        ClusterBridgeEvent::ClusterUpdated(outcome)
            if modal.is_open && outcome.cluster_id == modal.cluster_id =>
        {
            modal.close();
            true
        }
        ClusterBridgeEvent::ClusterUpdateFailed {
            cluster_id,
            message,
        } if modal.is_open && cluster_id == &modal.cluster_id => {
            modal.is_submitting = false;
            modal.submit_error = Some(message.clone());
            true
        }
        _ => false,
    }
}

pub fn apply_workload_action_event(
    active_cluster_id: Option<&str>,
    modal: &mut WorkloadActionModalState,
    toast: &mut ActionToastState,
    drawer: &mut ResourceDrawerState,
    resources: &mut WorkspaceResourcesState,
    event: &ClusterBridgeEvent,
) -> Option<(u64, ActionToastKind, Vec<ClusterBridgeCommand>)> {
    match event {
        ClusterBridgeEvent::ClusterConnected {
            reused_connection: true,
            ..
        } => None,
        ClusterBridgeEvent::ClusterConnected { .. }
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
        )
        | ClusterBridgeEvent::ClusterUnreachable { .. }
        | ClusterBridgeEvent::ConnectionError { .. }
        | ClusterBridgeEvent::ClusterDisconnected { .. } => {
            modal.reset_for_disconnect();
            toast.reset_for_disconnect();
            None
        }
        ClusterBridgeEvent::WorkloadActionSucceeded {
            cluster_id,
            action,
            kind,
            namespace,
            name,
            message,
        } => {
            if active_cluster_id != Some(cluster_id.as_str()) {
                return None;
            }
            if modal.is_submitting() && modal.matches_single_target(kind, namespace, name) {
                modal.close();
            }
            if let Some(mutation_kind) = PendingMutationKind::from_workload_action(*action) {
                resources.confirm_optimistic_mutation(
                    cluster_id,
                    kind,
                    namespace,
                    name,
                    mutation_kind,
                );
            }
            if *action == WorkloadActionKind::Delete {
                drawer.close_if_deleted(kind, namespace, name);
            }
            let title = match action {
                WorkloadActionKind::Scale => format!("Scaled {kind}"),
                WorkloadActionKind::UpdateImage => format!("Updated {kind} Image"),
                WorkloadActionKind::Restart => format!("Restarted {kind}"),
                WorkloadActionKind::RestartPod => "Restarted Pod".to_string(),
                WorkloadActionKind::TriggerCronJob => "Triggered CronJob".to_string(),
                WorkloadActionKind::Delete => format!("Deleted {kind}"),
                WorkloadActionKind::PauseRollout => format!("Paused {kind} Rollout"),
                WorkloadActionKind::ResumeRollout => format!("Resumed {kind} Rollout"),
                WorkloadActionKind::Rollback => format!("Rolled Back {kind}"),
                WorkloadActionKind::CordonNode => "Cordoned Node".to_string(),
                WorkloadActionKind::UncordonNode => "Uncordoned Node".to_string(),
            };
            let toast_id = toast.show_success(title, message.clone());
            let refresh_commands = refresh_commands_for_kind(resources, kind);
            Some((toast_id, ActionToastKind::Success, refresh_commands))
        }
        ClusterBridgeEvent::BulkWorkloadActionCompleted {
            cluster_id,
            kind,
            action,
            targets,
            failed_targets,
            succeeded,
            failed,
            first_error,
        } => {
            if active_cluster_id != Some(cluster_id.as_str()) {
                return None;
            }
            if modal.is_bulk_for(kind, *action) {
                modal.close();
            }
            let mutation_kind = PendingMutationKind::from_bulk_action(*action);
            for target in targets {
                let (eff_kind, ns) =
                    WorkspaceResourcesState::resolve_bulk_target_kind_and_ns(target, kind);
                let is_failed = failed_targets.iter().any(|failed_target| {
                    let (failed_kind, failed_ns) =
                        WorkspaceResourcesState::resolve_bulk_target_kind_and_ns(
                            failed_target,
                            kind,
                        );
                    failed_kind == eff_kind && failed_ns == ns && failed_target.name == target.name
                });
                if is_failed {
                    resources.rollback_optimistic_mutation(
                        cluster_id,
                        eff_kind,
                        ns,
                        &target.name,
                        mutation_kind,
                    );
                } else {
                    resources.confirm_optimistic_mutation(
                        cluster_id,
                        eff_kind,
                        ns,
                        &target.name,
                        mutation_kind,
                    );
                    if *action == crate::state::BulkWorkloadActionKind::Delete {
                        drawer.close_if_deleted(eff_kind, ns, &target.name);
                    }
                }
            }
            clear_checked_rows_for_kind(resources, kind);
            let (title, message) = crate::state::format_bulk_action_summary(
                *action,
                kind,
                *succeeded,
                *failed,
                first_error.as_deref(),
            );
            let (toast_id, toast_kind) = if *failed == 0 {
                (toast.show_success(title, message), ActionToastKind::Success)
            } else if *succeeded > 0 {
                (toast.show_warning(title, message), ActionToastKind::Warning)
            } else {
                (toast.show_error(title, message), ActionToastKind::Error)
            };
            let refresh_commands = if *succeeded > 0 {
                refresh_commands_for_kind(resources, kind)
            } else {
                Vec::new()
            };
            Some((toast_id, toast_kind, refresh_commands))
        }
        ClusterBridgeEvent::WorkloadActionFailed {
            cluster_id,
            action,
            kind,
            namespace,
            name,
            message,
        } => {
            if active_cluster_id != Some(cluster_id.as_str()) {
                return None;
            }
            if let Some(mutation_kind) = PendingMutationKind::from_workload_action(*action) {
                resources.rollback_optimistic_mutation(
                    cluster_id,
                    kind,
                    namespace,
                    name,
                    mutation_kind,
                );
            }
            if modal.is_submitting() && modal.matches_single_target(kind, namespace, name) {
                modal.set_error(message.clone());
            }
            let title = match action {
                WorkloadActionKind::Scale => format!("Scale {kind} Failed"),
                WorkloadActionKind::UpdateImage => format!("Update {kind} Image Failed"),
                WorkloadActionKind::Restart => format!("Restart {kind} Failed"),
                WorkloadActionKind::RestartPod => "Restart Pod Failed".to_string(),
                WorkloadActionKind::TriggerCronJob => "Trigger CronJob Failed".to_string(),
                WorkloadActionKind::Delete => format!("Delete {kind} Failed"),
                WorkloadActionKind::PauseRollout => format!("Pause {kind} Rollout Failed"),
                WorkloadActionKind::ResumeRollout => format!("Resume {kind} Rollout Failed"),
                WorkloadActionKind::Rollback => format!("Rollback {kind} Failed"),
                WorkloadActionKind::CordonNode => "Cordon Node Failed".to_string(),
                WorkloadActionKind::UncordonNode => "Uncordon Node Failed".to_string(),
            };
            let toast_id = toast.show_error(title, message.clone());
            Some((toast_id, ActionToastKind::Error, Vec::new()))
        }
        _ => None,
    }
}

fn refresh_commands_for_kind(
    resources: &mut WorkspaceResourcesState,
    kind: &str,
) -> Vec<ClusterBridgeCommand> {
    let mut refresh_commands = Vec::new();
    match kind {
        "Deployment" => {
            if let Some(cmd) = resources.deployments.begin_refresh() {
                refresh_commands.push(cmd);
            }
        }
        "StatefulSet" => {
            if let Some(cmd) = resources.statefulsets.begin_refresh() {
                refresh_commands.push(cmd);
            }
        }
        "DaemonSet" => {
            if let Some(cmd) = resources.daemonsets.begin_refresh() {
                refresh_commands.push(cmd);
            }
        }
        "ReplicaSet" => {
            if let Some(cmd) = resources.replicasets.begin_refresh() {
                refresh_commands.push(cmd);
            }
        }
        "Pod" => {
            if let Some(cmd) = resources.pods.begin_refresh() {
                refresh_commands.push(cmd);
            }
        }
        "CronJob" => {
            if let Some(cmd) = resources.cronjobs.begin_refresh() {
                refresh_commands.push(cmd);
            }
            if !resources.jobs.jobs.is_empty()
                && let Some(cmd) = resources.jobs.begin_refresh()
            {
                refresh_commands.push(cmd);
            }
        }
        "Job" => {
            if let Some(cmd) = resources.jobs.begin_refresh() {
                refresh_commands.push(cmd);
            }
        }
        "Service" => {
            if let Some(cmd) = resources.services.begin_refresh() {
                refresh_commands.push(cmd);
            }
        }
        "Ingress" => {
            if let Some(cmd) = resources.ingresses.begin_refresh() {
                refresh_commands.push(cmd);
            }
        }
        "ConfigMap" => {
            if let Some(cmd) = resources.configmaps.begin_refresh() {
                refresh_commands.push(cmd);
            }
        }
        "Secret" => {
            if let Some(cmd) = resources.secrets.begin_refresh() {
                refresh_commands.push(cmd);
            }
        }
        "NetworkPolicy" => {
            if let Some(cmd) = resources.network_policies.begin_refresh() {
                refresh_commands.push(cmd);
            }
        }
        "PodSecurity" => {
            if let Some(cmd) = resources.pod_security.begin_refresh() {
                refresh_commands.push(cmd);
            }
        }
        "ResourceQuota" | "LimitRange" => {
            if let Some(cmd) = resources.resource_quotas.begin_refresh() {
                refresh_commands.push(cmd);
            }
        }
        "AdmissionWebhook" | "ValidatingWebhookConfiguration" | "MutatingWebhookConfiguration" => {
            if let Some(cmd) = resources.list_views.admission_webhooks.begin_refresh() {
                refresh_commands.push(cmd);
            }
        }
        "HorizontalPodAutoscaler" => {
            if let Some(cmd) = resources.list_views.hpas.begin_refresh() {
                refresh_commands.push(cmd);
            }
        }
        "StorageClass" => {
            if let Some(cmd) = resources.list_views.storage_classes.begin_refresh() {
                refresh_commands.push(cmd);
            }
        }
        "Namespace" => {
            if let Some(cmd) = resources.namespaces.begin_refresh() {
                refresh_commands.push(cmd);
            }
        }
        "PersistentVolume" => {
            if let Some(cmd) = resources.persistent_volumes.begin_refresh() {
                refresh_commands.push(cmd);
            }
        }
        "PersistentVolumeClaim" => {
            if let Some(cmd) = resources.persistent_volume_claims.begin_refresh() {
                refresh_commands.push(cmd);
            }
        }
        "Node" => {
            if let Some(cmd) = resources.nodes.begin_refresh() {
                refresh_commands.push(cmd);
            }
        }
        "Event" => {
            if let Some(cmd) = resources.events.begin_refresh() {
                refresh_commands.push(cmd);
            }
        }
        "ServiceAccount" => {
            if let Some(cmd) = resources.list_views.service_accounts.begin_refresh() {
                refresh_commands.push(cmd);
            }
        }
        "Role" => {
            if let Some(cmd) = resources.list_views.roles.begin_refresh() {
                refresh_commands.push(cmd);
            }
        }
        "RoleBinding" => {
            if let Some(cmd) = resources.list_views.role_bindings.begin_refresh() {
                refresh_commands.push(cmd);
            }
        }
        "ClusterRole" => {
            if let Some(cmd) = resources.list_views.cluster_roles.begin_refresh() {
                refresh_commands.push(cmd);
            }
        }
        "ClusterRoleBinding" => {
            if let Some(cmd) = resources.list_views.cluster_role_bindings.begin_refresh() {
                refresh_commands.push(cmd);
            }
        }
        _ => {}
    }
    refresh_commands
}

fn clear_checked_rows_for_kind(resources: &mut WorkspaceResourcesState, kind: &str) {
    if let Some(table) = resources.table_mut_for_kind(kind) {
        table.clear_checked_rows();
    }
}

pub fn apply_drawer_lifecycle_for_event(
    drawer: &mut ResourceDrawerState,
    event: &ClusterBridgeEvent,
) {
    match event {
        ClusterBridgeEvent::ClusterConnected {
            reused_connection: true,
            ..
        } => {}
        ClusterBridgeEvent::ClusterConnected { .. }
        | ClusterBridgeEvent::ClusterUnreachable { .. }
        | ClusterBridgeEvent::ConnectionError { .. }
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
            drawer.reset_for_context_change();
        }
        ClusterBridgeEvent::ResourceYamlLoaded {
            cluster_id,
            generation,
            kind,
            namespace,
            name,
            yaml,
        } => {
            drawer.apply_yaml_loaded(
                cluster_id,
                *generation,
                kind,
                namespace.as_deref(),
                name,
                yaml.clone(),
            );
        }
        ClusterBridgeEvent::ResourceYamlLoadFailed {
            cluster_id,
            generation,
            kind,
            namespace,
            name,
            message,
        } => {
            drawer.apply_yaml_failed(
                cluster_id,
                *generation,
                kind,
                namespace.as_deref(),
                name,
                message.clone(),
            );
        }
        ClusterBridgeEvent::HelmReleaseDetailLoaded {
            cluster_id,
            generation,
            detail,
        } => {
            drawer.apply_helm_detail_loaded(cluster_id, *generation, detail.clone());
        }
        ClusterBridgeEvent::HelmReleaseDetailLoadFailed {
            cluster_id,
            generation,
            namespace,
            name,
            revision: _,
            forbidden,
            message,
        } => {
            drawer.apply_helm_detail_failed(
                cluster_id,
                *generation,
                namespace,
                name,
                *forbidden,
                message.clone(),
            );
        }
        _ => {}
    }
}

/// Single formatter for active-context live kubeconfig sync notifications and toasts,
/// gated on `active_cluster_id` matching the synced `active_context_name`.
pub fn live_sync_active_feedback(
    active_cluster_id: Option<&str>,
    event: &ClusterBridgeEvent,
) -> Option<(NotificationSeverity, String, String)> {
    let ClusterBridgeEvent::KubeconfigLiveSynced {
        active_context_name,
        active_refresh,
        refresh_error,
        active_context_removed,
        ..
    } = event
    else {
        return None;
    };

    if active_cluster_id.is_none() || active_cluster_id != active_context_name.as_deref() {
        return None;
    }

    if let Some(outcome) = active_refresh {
        if outcome.healthy {
            Some((
                NotificationSeverity::Info,
                "Credentials Refreshed".to_string(),
                format!("Updated credentials for \"{}\".", outcome.context_name),
            ))
        } else {
            let err = outcome
                .error_message
                .as_deref()
                .unwrap_or("Unable to reach cluster API server.");
            Some((
                NotificationSeverity::Warning,
                "Cluster Auth/Endpoint Error".to_string(),
                format!(
                    "Credentials updated for \"{}\", but connection failed: {err}",
                    outcome.context_name
                ),
            ))
        }
    } else if let Some(err) = refresh_error {
        let ctx = active_context_name.as_deref().unwrap_or("active context");
        Some((
            NotificationSeverity::Warning,
            "Cluster Auth/Endpoint Error".to_string(),
            format!("Failed to rebuild client for \"{ctx}\" after kubeconfig update: {err}"),
        ))
    } else if *active_context_removed {
        let ctx = active_context_name.as_deref().unwrap_or("active context");
        Some((
            NotificationSeverity::Warning,
            "Active Context Removed".to_string(),
            format!(
                "Active context \"{ctx}\" was removed from kubeconfig. Switch clusters or disconnect when ready."
            ),
        ))
    } else {
        None
    }
}

pub fn notification_from_bridge_event(
    event: &ClusterBridgeEvent,
) -> Option<(NotificationSeverity, String, String)> {
    match event {
        ClusterBridgeEvent::KubeconfigLiveSynced { .. } => None,
        ClusterBridgeEvent::WorkloadActionSucceeded {
            kind,
            name,
            message,
            ..
        } => Some((
            NotificationSeverity::Success,
            format!("{kind} {name}"),
            message.clone(),
        )),
        ClusterBridgeEvent::WorkloadActionFailed {
            kind,
            name,
            message,
            ..
        } => Some((
            NotificationSeverity::Error,
            format!("Action failed: {kind} {name}"),
            message.clone(),
        )),
        ClusterBridgeEvent::BulkWorkloadActionCompleted {
            kind,
            action,
            succeeded,
            failed,
            first_error,
            ..
        } => {
            let (title, message) = crate::state::format_bulk_action_summary(
                *action,
                kind,
                *succeeded,
                *failed,
                first_error.as_deref(),
            );
            let severity = if *failed == 0 {
                NotificationSeverity::Success
            } else if *succeeded > 0 {
                NotificationSeverity::Warning
            } else {
                NotificationSeverity::Error
            };
            Some((severity, title, message))
        }
        ClusterBridgeEvent::ResourceApplied {
            kind,
            name,
            message,
            ..
        } => Some((
            NotificationSeverity::Success,
            format!("Updated {kind} {name}"),
            message.clone(),
        )),
        ClusterBridgeEvent::ResourceApplyFailed {
            kind,
            name,
            message,
            ..
        } => Some((
            NotificationSeverity::Error,
            format!("Update failed: {kind} {name}"),
            message.clone(),
        )),
        ClusterBridgeEvent::ResourceCreated {
            kind,
            name,
            message,
            ..
        } => Some((
            NotificationSeverity::Success,
            format!("Created {kind} {name}"),
            message.clone(),
        )),
        ClusterBridgeEvent::ResourceCreateFailed { kind, message, .. } => Some((
            NotificationSeverity::Error,
            format!("Create failed: {kind}"),
            message.clone(),
        )),
        ClusterBridgeEvent::PortForwardFailed { message, .. } => Some((
            NotificationSeverity::Error,
            "Port Forward Failed".to_string(),
            message.clone(),
        )),
        ClusterBridgeEvent::SettingsSaveFailed { message, .. } => Some((
            NotificationSeverity::Error,
            "Settings Save Failed".to_string(),
            message.clone(),
        )),
        ClusterBridgeEvent::AppUpdateUpToDate {
            current_version,
            manual: true,
        } => Some((
            NotificationSeverity::Info,
            "Up to Date".to_string(),
            format!("Orbit v{current_version} is the latest version."),
        )),
        ClusterBridgeEvent::AppUpdateReady {
            staged,
            manual: true,
        } => Some((
            NotificationSeverity::Info,
            "Update Ready".to_string(),
            format!(
                "Orbit v{} has been downloaded and is ready to install.",
                staged.version
            ),
        )),
        ClusterBridgeEvent::AppUpdateCheckFailed {
            message,
            manual: true,
        } => Some((
            NotificationSeverity::Error,
            "Update Check Failed".to_string(),
            message.clone(),
        )),
        ClusterBridgeEvent::AppUpdateApplyFailed {
            message,
            binary_replaced,
        } => {
            if *binary_replaced {
                Some((
                    NotificationSeverity::Warning,
                    "Restart Required".to_string(),
                    format!(
                        "Update installed, but automatic relaunch failed: {message}. Please restart Orbit manually."
                    ),
                ))
            } else {
                Some((
                    NotificationSeverity::Error,
                    "Update Failed".to_string(),
                    message.clone(),
                ))
            }
        }
        ClusterBridgeEvent::ConnectionError {
            cluster_id,
            message,
            ..
        } => Some((
            NotificationSeverity::Error,
            cluster_id
                .as_deref()
                .map(|id| format!("Connection Error ({id})"))
                .unwrap_or_else(|| "Connection Error".to_string()),
            message.clone(),
        )),
        ClusterBridgeEvent::ClusterUnreachable { outcome, .. } => Some((
            NotificationSeverity::Warning,
            format!("Cluster Unreachable ({})", outcome.context_name),
            outcome
                .error_message
                .clone()
                .unwrap_or_else(|| "Cluster did not respond.".to_string()),
        )),
        ClusterBridgeEvent::AddClusterFailed { message } => Some((
            NotificationSeverity::Error,
            "Add Cluster Failed".to_string(),
            message.clone(),
        )),
        ClusterBridgeEvent::ClusterUpdateFailed { message, .. } => Some((
            NotificationSeverity::Error,
            "Update Cluster Failed".to_string(),
            message.clone(),
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{ClusterConnectionState, DeploymentsLoadStatus};
    use orbit_core::kubernetes::manager::ClusterSwitchOutcome;
    use orbit_core::kubernetes::models::{ClusterInfo, UserProfileInfo};

    #[test]
    fn coordinator_select_view_and_disconnect_roundtrip_via_workspace_resources() {
        let mut switcher = ClusterSwitcherState::default();
        let mut sidebar = SidebarLayoutState::default();
        let mut resources = WorkspaceResourcesState::default();
        let mut tabs = WorkspaceTabsState::default();
        let mut drawer = ResourceDrawerState::default();

        let connect_event = ClusterBridgeEvent::ClusterConnected {
            generation: 0,
            outcome: ClusterSwitchOutcome {
                context_name: "ctx-prod".to_string(),
                healthy: true,
                k8s_version: Some("v1.30.0".to_string()),
                error_message: None,
            },
            clusters: vec![ClusterInfo {
                id: "ctx-prod".to_string(),
                name: "ctx-prod".to_string(),
                status: "online".to_string(),
                alias: None,
                tags: Vec::new(),
                color: None,
                description: None,
                server_url: Some("https://127.0.0.1:6443".to_string()),
                safe_mode: false,
            }],
            profile: UserProfileInfo {
                active_context: Some("ctx-prod".to_string()),
                user_name: None,
                auth_type: "token".to_string(),
                cluster_name: Some("ctx-prod".to_string()),
                server_url: Some("https://127.0.0.1:6443".to_string()),
                kubeconfig_paths: Vec::new(),
                k8s_version: Some("v1.30.0".to_string()),
            },
            reused_connection: false,
            evicted_cluster_id: None,
        };

        let connect_cmds = apply_cluster_event_with_tabs(
            &mut switcher,
            &mut sidebar,
            &mut resources,
            &mut tabs,
            connect_event,
        );
        assert!(matches!(
            switcher.connection_state,
            ClusterConnectionState::Connected { .. }
        ));
        assert!(
            connect_cmds
                .iter()
                .any(|c| matches!(c, ClusterBridgeCommand::LoadOverview { .. }))
        );

        let select_cmds = select_workspace_view_with_tabs(
            &switcher,
            &mut sidebar,
            &mut resources,
            &mut tabs,
            WorkspaceView::Deployments,
        );
        assert_eq!(sidebar.active_view, WorkspaceView::Deployments);
        assert_eq!(resources.deployments.status, DeploymentsLoadStatus::Loading);
        assert!(
            select_cmds
                .iter()
                .any(|c| matches!(c, ClusterBridgeCommand::LoadDeployments { .. }))
        );

        let (handled, shortcut_cmds) = handle_tab_shortcut_with_state(
            &switcher,
            &mut sidebar,
            &mut resources,
            &mut tabs,
            "tab",
            KeyShortcutModifiers {
                ctrl: true,
                shift: false,
                platform: false,
            },
        );
        assert!(handled);
        assert!(!shortcut_cmds.is_empty());

        let disconnect_cmd = disconnect_cluster_with_state(
            &mut switcher,
            &mut sidebar,
            &mut resources,
            &mut tabs,
            &mut drawer,
        );
        assert_eq!(
            disconnect_cmd,
            Some(ClusterBridgeCommand::DisconnectCluster {
                cluster_id: Some("ctx-prod".to_string()),
                generation: 1,
            })
        );
        assert_eq!(resources.deployments.status, DeploymentsLoadStatus::Idle);
        assert!(resources.deployments.cluster_id.is_none());
    }

    #[test]
    fn test_cluster_switcher_coordinator_ignores_stale_transition_events() {
        let mut switcher = ClusterSwitcherState::new();
        let mut sidebar = SidebarLayoutState::new();
        let mut resources = WorkspaceResourcesState::default();
        let mut tabs = WorkspaceTabsState::new();

        let make_connect = |generation: u64, ctx: &str| ClusterBridgeEvent::ClusterConnected {
            generation,
            outcome: ClusterSwitchOutcome {
                context_name: ctx.to_string(),
                healthy: true,
                k8s_version: Some("v1.31.0".to_string()),
                error_message: None,
            },
            clusters: vec![
                ClusterInfo {
                    id: "ctx-a".to_string(),
                    name: "ctx-a".to_string(),
                    status: "online".to_string(),
                    alias: None,
                    tags: Vec::new(),
                    color: None,
                    description: None,
                    server_url: Some("https://10.0.0.1:6443".to_string()),
                    safe_mode: false,
                },
                ClusterInfo {
                    id: "ctx-b".to_string(),
                    name: "ctx-b".to_string(),
                    status: "online".to_string(),
                    alias: None,
                    tags: Vec::new(),
                    color: None,
                    description: None,
                    server_url: Some("https://10.0.0.2:6443".to_string()),
                    safe_mode: false,
                },
            ],
            profile: UserProfileInfo {
                active_context: Some(ctx.to_string()),
                user_name: None,
                auth_type: "token".to_string(),
                cluster_name: Some(ctx.to_string()),
                server_url: None,
                kubeconfig_paths: Vec::new(),
                k8s_version: Some("v1.31.0".to_string()),
            },
            reused_connection: false,
            evicted_cluster_id: None,
        };

        assert_eq!(
            switcher.begin_switch("ctx-a"),
            Some(ClusterBridgeCommand::SwitchCluster {
                cluster_id: "ctx-a".to_string(),
                generation: 1,
            })
        );
        assert_eq!(
            switcher.begin_switch("ctx-b"),
            Some(ClusterBridgeCommand::SwitchCluster {
                cluster_id: "ctx-b".to_string(),
                generation: 2,
            })
        );

        let stale_cmds = apply_cluster_event_with_tabs(
            &mut switcher,
            &mut sidebar,
            &mut resources,
            &mut tabs,
            make_connect(1, "ctx-a"),
        );
        assert!(stale_cmds.is_empty());
        assert_eq!(switcher.active_cluster_id, None);
        assert_eq!(
            switcher.connection_state,
            ClusterConnectionState::Connecting {
                cluster_id: "ctx-b".to_string(),
                display_name: "ctx-b".to_string(),
            }
        );

        let fresh_cmds = apply_cluster_event_with_tabs(
            &mut switcher,
            &mut sidebar,
            &mut resources,
            &mut tabs,
            make_connect(2, "ctx-b"),
        );
        assert!(fresh_cmds.iter().any(|cmd| matches!(
            cmd,
            ClusterBridgeCommand::LoadOverview { cluster_id, .. } if cluster_id == "ctx-b"
        )));
        assert_eq!(switcher.active_cluster_id.as_deref(), Some("ctx-b"));

        let stale_disconnect = apply_cluster_event_with_tabs(
            &mut switcher,
            &mut sidebar,
            &mut resources,
            &mut tabs,
            ClusterBridgeEvent::ClusterDisconnected {
                generation: 1,
                previous_cluster_id: Some("ctx-a".to_string()),
                clusters: Vec::new(),
                next_active_cluster_id: None,
    next_active_profile: None,
},
        );
        assert!(stale_disconnect.is_empty());
        assert_eq!(switcher.active_cluster_id.as_deref(), Some("ctx-b"));

        let stale_unreachable = apply_cluster_event_with_tabs(
            &mut switcher,
            &mut sidebar,
            &mut resources,
            &mut tabs,
            ClusterBridgeEvent::ClusterUnreachable {
                generation: 1,
                outcome: ClusterSwitchOutcome {
                    context_name: "ctx-a".to_string(),
                    healthy: false,
                    k8s_version: None,
                    error_message: Some("timeout".to_string()),
                },
                clusters: Vec::new(),
                profile: UserProfileInfo {
                    active_context: Some("ctx-a".to_string()),
                    user_name: None,
                    auth_type: "token".to_string(),
                    cluster_name: Some("ctx-a".to_string()),
                    server_url: None,
                    kubeconfig_paths: Vec::new(),
                    k8s_version: None,
                },
            },
        );
        assert!(stale_unreachable.is_empty());
        assert_eq!(switcher.active_cluster_id.as_deref(), Some("ctx-b"));
    }

    #[test]
    fn desired_watch_kinds_always_includes_namespaces_plus_open_tabs() {
        let mut tabs = WorkspaceTabsState::new();
        tabs.activate_cluster("ctx-a");
        tabs.close_all_tabs();

        assert_eq!(
            desired_watch_kinds(&tabs, WorkspaceView::Overview),
            vec![WatchResourceKind::Namespaces]
        );

        tabs.open_tab(WorkspaceView::Services);
        tabs.open_tab(WorkspaceView::Pods);
        tabs.open_tab(WorkspaceView::Services);

        assert_eq!(
            desired_watch_kinds(&tabs, WorkspaceView::Pods),
            vec![
                WatchResourceKind::Namespaces,
                WatchResourceKind::Pods,
                WatchResourceKind::Services,
            ]
        );
    }

    #[test]
    fn opening_and_closing_tabs_emits_sync_active_watchers() {
        let mut switcher = ClusterSwitcherState::new();
        let mut sidebar = SidebarLayoutState::new();
        let mut resources = WorkspaceResourcesState::default();
        let mut tabs = WorkspaceTabsState::new();

        let connect_event = ClusterBridgeEvent::ClusterConnected {
            generation: 0,
            outcome: ClusterSwitchOutcome {
                context_name: "ctx-a".to_string(),
                healthy: true,
                k8s_version: Some("v1.31.0".to_string()),
                error_message: None,
            },
            clusters: Vec::new(),
            profile: UserProfileInfo {
                active_context: Some("ctx-a".to_string()),
                user_name: None,
                auth_type: "Certificate".to_string(),
                cluster_name: Some("ctx-a".to_string()),
                server_url: None,
                kubeconfig_paths: Vec::new(),
                k8s_version: Some("v1.31.0".to_string()),
            },
            reused_connection: false,
            evicted_cluster_id: None,
        };
        let connect_cmds = apply_cluster_event_with_tabs(
            &mut switcher,
            &mut sidebar,
            &mut resources,
            &mut tabs,
            connect_event,
        );
        assert!(connect_cmds.iter().any(|c| matches!(
            c,
            ClusterBridgeCommand::SyncActiveWatchers { cluster_id, kinds, .. }
            if cluster_id == "ctx-a" && kinds == &[WatchResourceKind::Namespaces]
        )));

        let open_cmds = select_workspace_view_with_tabs(
            &switcher,
            &mut sidebar,
            &mut resources,
            &mut tabs,
            WorkspaceView::Pods,
        );
        assert!(open_cmds.iter().any(|c| matches!(
            c,
            ClusterBridgeCommand::SyncActiveWatchers { kinds, .. }
            if kinds == &[WatchResourceKind::Namespaces, WatchResourceKind::Pods]
        )));

        let (handled, close_cmds) = handle_tab_shortcut_with_state(
            &switcher,
            &mut sidebar,
            &mut resources,
            &mut tabs,
            "w",
            KeyShortcutModifiers {
                ctrl: true,
                shift: false,
                platform: false,
            },
        );
        assert!(handled);
        assert!(close_cmds.iter().any(|c| matches!(
            c,
            ClusterBridgeCommand::SyncActiveWatchers { kinds, .. }
            if kinds == &[WatchResourceKind::Namespaces]
        )));
    }

    #[test]
    fn resource_watch_updated_applies_to_pods_and_reports_visibility() {
        use orbit_core::kubernetes::models::PodInfo;
        use orbit_core::kubernetes::watchers::{WatchAction, WatchItem, WatchUpdate};

        let mut resources = WorkspaceResourcesState::default();
        let _ = resources.pods.begin_load_for_cluster("ctx-a");
        let watch_gen = resources.begin_watch_session();

        let make_pod = |status: &str| PodInfo {
            name: "api-0".to_string(),
            namespace: "prod".to_string(),
            status: status.to_string(),
            age: "1m".to_string(),
            cpu: None,
            memory: None,
            cpu_cores: None,
            memory_bytes: None,
            cpu_pct: None,
            memory_pct: None,
            node: Some("node-1".to_string()),
            restarts: 0,
            images: Vec::new(),
            labels: Default::default(),
            annotations: Default::default(),
            ip: None,
            node_ip: None,
            controlled_by: None,
            qos_class: None,
            containers: Vec::new(),
        };

        let (bg_outcome, _) = apply_resource_watch_update(
            &mut resources,
            "ctx-a",
            watch_gen,
            ResourceWatchPayload::Pods(WatchUpdate::Delta(vec![WatchItem {
                key: "prod/api-0".to_string(),
                action: WatchAction::Applied,
                item: make_pod("Pending"),
            }])),
            WorkspaceView::Deployments,
            None,
        );
        assert!(bg_outcome.mutated);
        assert!(!bg_outcome.affects_active_ui);
        assert_eq!(resources.pods.pods.len(), 1);

        let (fg_outcome, _) = apply_resource_watch_update(
            &mut resources,
            "ctx-a",
            watch_gen,
            ResourceWatchPayload::Pods(WatchUpdate::Delta(vec![WatchItem {
                key: "prod/api-0".to_string(),
                action: WatchAction::Applied,
                item: make_pod("Running"),
            }])),
            WorkspaceView::Pods,
            None,
        );
        assert!(fg_outcome.mutated);
        assert!(fg_outcome.affects_active_ui);
        assert_eq!(resources.pods.pods[0].status, "Running");

        let drawer = ResourceDrawerTarget::Pod {
            name: "api-0".to_string(),
            namespace: "prod".to_string(),
        };
        let (drawer_outcome, _) = apply_resource_watch_update(
            &mut resources,
            "ctx-a",
            watch_gen,
            ResourceWatchPayload::Pods(WatchUpdate::Delta(vec![WatchItem {
                key: "prod/api-0".to_string(),
                action: WatchAction::Applied,
                item: make_pod("Succeeded"),
            }])),
            WorkspaceView::Deployments,
            Some(&drawer),
        );
        assert!(drawer_outcome.mutated);
        assert!(drawer_outcome.affects_active_ui);
    }

    #[test]
    fn cluster_disconnect_clears_watch_state_and_bumps_generation() {
        use orbit_core::kubernetes::models::NodeInfo;
        use orbit_core::kubernetes::watchers::WatchUpdate;

        let mut resources = WorkspaceResourcesState::default();
        let _ = resources.nodes.begin_load_for_cluster("ctx-a");
        let gen_before = resources.begin_watch_session();

        resources.reset_all_for_disconnect();
        assert!(resources.watch_generation > gen_before);
        assert!(resources.last_synced_watch_cluster.is_none());

        let (outcome, _) = apply_resource_watch_update(
            &mut resources,
            "ctx-a",
            gen_before,
            ResourceWatchPayload::Nodes(WatchUpdate::Reset(vec![(
                "node-1".to_string(),
                NodeInfo {
                    name: "node-1".to_string(),
                    status: "Ready".to_string(),
                    role: "worker".to_string(),
                    version: "v1.31.0".to_string(),
                    cpu_pct: 0.0,
                    cpu_used: String::new(),
                    cpu_total: String::new(),
                    mem_pct: 0.0,
                    mem_used: String::new(),
                    mem_total: String::new(),
                    pods_count: 0,
                    pods_limit: 110,
                    uptime: String::new(),
                    created_at: None,
                    labels: Vec::new(),
                    labels_map: Default::default(),
                    annotations: Default::default(),
                    is_cordoned: false,
                    node_info: None,
                    addresses: Vec::new(),
                    conditions: Vec::new(),
                    taints: Vec::new(),
                    capacity: None,
                    allocatable: None,
                    images_count: 0,
                },
            )])),
            WorkspaceView::Nodes,
            None,
        );
        assert!(!outcome.mutated);
        assert!(!outcome.affects_active_ui);
        assert!(resources.nodes.nodes.is_empty());
    }

    #[test]
    fn namespace_watch_delete_prunes_all_affected_views_and_emits_save_commands() {
        use orbit_core::kubernetes::models::NamespaceInfo;
        use orbit_core::kubernetes::watchers::{WatchAction, WatchItem, WatchUpdate};

        let make_ns = |name: &str| NamespaceInfo {
            name: name.to_string(),
            status: "Active".to_string(),
            is_system: false,
            age: "1d".to_string(),
            labels: Default::default(),
            annotations: Default::default(),
            uid: format!("uid-{name}"),
            created: String::new(),
        };

        let mut resources = WorkspaceResourcesState::default();
        let _ = resources.namespaces.begin_load_for_cluster("ctx-a");
        let watch_gen = resources.begin_watch_session();
        let _ = resources.namespaces.apply_loaded(
            "ctx-a",
            1,
            vec![make_ns("default"), make_ns("deleted-ns")],
        );

        resources
            .namespaces
            .toggle_namespace_for_view(WorkspaceView::Pods, "deleted-ns");
        resources
            .namespaces
            .toggle_namespace_for_view(WorkspaceView::Deployments, "default");
        resources
            .namespaces
            .toggle_namespace_for_view(WorkspaceView::Deployments, "deleted-ns");

        let (outcome, mut follow_ups) = apply_resource_watch_update(
            &mut resources,
            "ctx-a",
            watch_gen,
            ResourceWatchPayload::Namespaces(WatchUpdate::Delta(vec![WatchItem {
                key: "deleted-ns".to_string(),
                action: WatchAction::Deleted,
                item: make_ns("deleted-ns"),
            }])),
            WorkspaceView::Pods,
            None,
        );
        assert!(outcome.mutated);
        follow_ups.sort_by(|a, b| format!("{a:?}").cmp(&format!("{b:?}")));
        assert_eq!(
            follow_ups,
            vec![
                ClusterBridgeCommand::SaveNamespaceSelection {
                    cluster_id: "ctx-a".to_string(),
                    view_id: WorkspaceView::Deployments.id().to_string(),
                    namespaces: vec!["default".to_string()],
                },
                ClusterBridgeCommand::SaveNamespaceSelection {
                    cluster_id: "ctx-a".to_string(),
                    view_id: WorkspaceView::Pods.id().to_string(),
                    namespaces: Vec::new(),
                },
            ]
        );
    }

    #[test]
    fn test_open_edit_tab_in_state_deduplicates_and_preserves_unsaved_edits() {
        let mut tabs = WorkspaceTabsState::new();
        tabs.activate_cluster("prod");
        let mut edit_tabs = HashMap::new();
        let mut next_id = 1_u64;

        let cmd1 = open_edit_tab_in_state(
            &mut tabs,
            &mut edit_tabs,
            &mut next_id,
            Some("prod"),
            "ConfigMap",
            Some("default"),
            "app-cfg",
        );
        assert!(matches!(
            cmd1,
            Some(ClusterBridgeCommand::LoadResourceForEdit { request_id: 1, .. })
        ));
        assert_eq!(edit_tabs.len(), 1);

        let target = EditTabTarget::new_edit("ConfigMap", Some("default".to_string()), "app-cfg");
        let raw = serde_json::json!({
            "apiVersion": "v1",
            "kind": "ConfigMap",
            "metadata": { "name": "app-cfg", "namespace": "default" },
            "data": { "k": "v1" }
        });
        let yaml = orbit_core::kubernetes::raw::format_raw_resource_yaml(&raw).expect("yaml");
        let entry = edit_tabs.get_mut(&target).expect("entry");
        entry.session.apply_loaded(1, raw, yaml);
        entry.session.update_yaml_from_editor(
            "apiVersion: v1\nkind: ConfigMap\ndata:\n  k: edited\n".to_string(),
        );
        assert!(entry.session.is_dirty());

        tabs.open_tab(WorkspaceView::Overview);
        let cmd2 = open_edit_tab_in_state(
            &mut tabs,
            &mut edit_tabs,
            &mut next_id,
            Some("prod"),
            "ConfigMap",
            Some("default"),
            "app-cfg",
        );
        assert!(cmd2.is_none());
        assert_eq!(
            tabs.active_tab(),
            Some(crate::navigation::WorkspaceTab::Edit(target.clone()))
        );
        assert!(edit_tabs.get(&target).expect("entry").session.is_dirty());
    }

    #[test]
    fn test_apply_edit_bridge_event_refreshes_resource_list_and_matching_drawer_on_success() {
        let mut tabs = WorkspaceTabsState::new();
        tabs.activate_cluster("prod");
        let mut edit_tabs = HashMap::new();
        let mut next_id = 1_u64;
        let _ = open_edit_tab_in_state(
            &mut tabs,
            &mut edit_tabs,
            &mut next_id,
            Some("prod"),
            "ConfigMap",
            Some("default"),
            "app-cfg",
        );

        let mut resources = WorkspaceResourcesState::default();
        let _ = resources.configmaps.begin_load_for_cluster("prod");
        let mut drawer = ResourceDrawerState {
            is_open: true,
            target: Some(ResourceDrawerTarget::ConfigMap {
                name: "app-cfg".to_string(),
                namespace: "default".to_string(),
            }),
            ..Default::default()
        };
        let mut toast = ActionToastState::default();

        let target = EditTabTarget::new_edit("ConfigMap", Some("default".to_string()), "app-cfg");
        let initial = serde_json::json!({
            "apiVersion": "v1",
            "kind": "ConfigMap",
            "metadata": { "name": "app-cfg", "namespace": "default", "resourceVersion": "1" },
            "data": { "k": "v1" }
        });
        let initial_yaml =
            orbit_core::kubernetes::raw::format_raw_resource_yaml(&initial).expect("yaml");
        let entry = edit_tabs.get_mut(&target).expect("entry");
        entry.session.apply_loaded(1, initial, initial_yaml);
        entry.session.update_yaml_from_editor(
            "apiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: app-cfg\n  namespace: default\ndata:\n  k: v2\n"
                .to_string(),
        );
        entry.session.begin_save(55).expect("begin save");

        let updated = serde_json::json!({
            "apiVersion": "v1",
            "kind": "ConfigMap",
            "metadata": { "name": "app-cfg", "namespace": "default", "resourceVersion": "2" },
            "data": { "k": "v2" }
        });
        let updated_yaml =
            orbit_core::kubernetes::raw::format_raw_resource_yaml(&updated).expect("yaml");
        let event = ClusterBridgeEvent::ResourceApplied {
            cluster_id: "prod".to_string(),
            request_id: 55,
            kind: "ConfigMap".to_string(),
            namespace: Some("default".to_string()),
            name: "app-cfg".to_string(),
            raw_json: updated,
            yaml: updated_yaml,
            message: "Updated ConfigMap 'default/app-cfg'.".to_string(),
        };

        let (toast_info, cmds) = apply_edit_bridge_event(
            &mut tabs,
            &mut edit_tabs,
            &mut resources,
            &mut drawer,
            &mut toast,
            Some("prod"),
            &event,
        )
        .expect("event handled");

        assert!(matches!(toast_info, Some((_, ActionToastKind::Success))));
        assert!(!edit_tabs.get(&target).expect("entry").session.is_dirty());
        assert!(
            cmds.iter()
                .any(|c| matches!(c, ClusterBridgeCommand::LoadConfigMaps { .. }))
        );
        assert!(cmds.iter().any(|c| matches!(
            c,
            ClusterBridgeCommand::LoadResourceYaml { name, .. } if name == "app-cfg"
        )));
    }

    #[test]
    fn test_apply_edit_bridge_event_preserves_edits_and_emits_error_toast_on_conflict() {
        let mut tabs = WorkspaceTabsState::new();
        tabs.activate_cluster("prod");
        let mut edit_tabs = HashMap::new();
        let mut next_id = 1_u64;
        let _ = open_edit_tab_in_state(
            &mut tabs,
            &mut edit_tabs,
            &mut next_id,
            Some("prod"),
            "ConfigMap",
            Some("default"),
            "app-cfg",
        );

        let target = EditTabTarget::new_edit("ConfigMap", Some("default".to_string()), "app-cfg");
        let initial = serde_json::json!({
            "apiVersion": "v1",
            "kind": "ConfigMap",
            "metadata": { "name": "app-cfg", "namespace": "default" },
            "data": { "k": "v1" }
        });
        let initial_yaml =
            orbit_core::kubernetes::raw::format_raw_resource_yaml(&initial).expect("yaml");
        let entry = edit_tabs.get_mut(&target).expect("entry");
        entry.session.apply_loaded(1, initial, initial_yaml);
        entry
            .session
            .switch_mode(orbit_core::kubernetes::edit_forms::EditMode::Yaml)
            .expect("switch to yaml");
        entry.session.update_yaml_from_editor(
            "apiVersion: v1\nkind: ConfigMap\ndata:\n  k: keep-me\n".to_string(),
        );
        entry.session.begin_save(12).expect("begin save");

        let mut resources = WorkspaceResourcesState::default();
        let mut drawer = ResourceDrawerState::default();
        let mut toast = ActionToastState::default();

        let event = ClusterBridgeEvent::ResourceApplyFailed {
            cluster_id: "prod".to_string(),
            request_id: 12,
            kind: "ConfigMap".to_string(),
            namespace: Some("default".to_string()),
            name: "app-cfg".to_string(),
            message: "the object has been modified".to_string(),
            is_conflict: true,
        };

        let (toast_info, cmds) = apply_edit_bridge_event(
            &mut tabs,
            &mut edit_tabs,
            &mut resources,
            &mut drawer,
            &mut toast,
            Some("prod"),
            &event,
        )
        .expect("event handled");

        assert!(matches!(toast_info, Some((_, ActionToastKind::Error))));
        assert!(cmds.is_empty());
        let session = &edit_tabs.get(&target).expect("entry").session;
        assert!(session.is_dirty());
        assert!(session.yaml_content.contains("keep-me"));
        assert!(
            session
                .inline_error
                .as_deref()
                .is_some_and(|e| e.contains("409"))
        );
    }

    #[test]
    fn test_closing_dirty_edit_tab_requires_confirmation_while_clean_tab_closes_immediately() {
        let mut tabs = WorkspaceTabsState::new();
        tabs.activate_cluster("prod");
        let mut edit_tabs = HashMap::new();
        let mut next_id = 1_u64;
        let _ = open_edit_tab_in_state(
            &mut tabs,
            &mut edit_tabs,
            &mut next_id,
            Some("prod"),
            "ConfigMap",
            Some("default"),
            "app-cfg",
        );

        let target = EditTabTarget::new_edit("ConfigMap", Some("default".to_string()), "app-cfg");
        let initial = serde_json::json!({
            "apiVersion": "v1",
            "kind": "ConfigMap",
            "metadata": { "name": "app-cfg", "namespace": "default" },
            "data": { "k": "v1" }
        });
        let initial_yaml =
            orbit_core::kubernetes::raw::format_raw_resource_yaml(&initial).expect("yaml");
        edit_tabs
            .get_mut(&target)
            .expect("entry")
            .session
            .apply_loaded(1, initial, initial_yaml);

        let action = views::edit::PendingCloseTabsAction::CloseSingle(
            crate::navigation::WorkspaceTab::Edit(target.clone()),
        );
        assert!(
            dirty_edit_tabs_for_close_action(&tabs, &edit_tabs, &action).is_empty(),
            "clean edit tab should close immediately without confirmation"
        );

        edit_tabs
            .get_mut(&target)
            .expect("entry")
            .session
            .update_yaml_from_editor(
                "apiVersion: v1\nkind: ConfigMap\ndata:\n  k: dirty\n".to_string(),
            );
        let dirty = dirty_edit_tabs_for_close_action(&tabs, &edit_tabs, &action);
        assert_eq!(dirty, vec![target]);

        let dialog = build_unsaved_changes_confirm_dialog("prod", &dirty);
        assert_eq!(dialog.spec.title, "Unsaved Changes");
        assert_eq!(dialog.spec.submit_label, "Discard Changes");
        assert!(!dialog.spec.requires_typed_confirmation);
    }

    #[test]
    fn test_build_stop_all_port_forwards_confirm_dialog_copy_and_flags() {
        let single = build_stop_all_port_forwards_confirm_dialog("prod", 1);
        assert_eq!(single.spec.cluster_name, "prod");
        assert_eq!(single.spec.kind, "Port Forwards");
        assert_eq!(single.spec.namespace, "");
        assert_eq!(single.spec.name, "1 active tunnel");
        assert_eq!(single.spec.title, "Stop All Port Forwards");
        assert_eq!(single.spec.submit_label, "Stop All");
        assert_eq!(single.spec.submitting_label, "Stopping...");
        assert!(single.spec.destructive);
        assert!(!single.spec.requires_typed_confirmation);
        assert!(single.can_submit());
        assert!(single.spec.description.contains("1 active tunnel"));

        let plural = build_stop_all_port_forwards_confirm_dialog("staging", 3);
        assert_eq!(plural.spec.cluster_name, "staging");
        assert_eq!(plural.spec.name, "3 active tunnels");
        assert!(plural.spec.description.contains("3 active tunnels"));
        assert!(plural.spec.destructive);
        assert!(!plural.spec.requires_typed_confirmation);
        assert!(plural.can_submit());
    }

    #[test]
    fn test_open_create_tab_in_state_initializes_locally_without_bridge_load_and_prefills_namespace()
     {
        let mut tabs = WorkspaceTabsState::new();
        tabs.activate_cluster("prod");
        let mut edit_tabs = HashMap::new();

        assert!(open_create_tab_in_state(
            &mut tabs,
            &mut edit_tabs,
            "Deployment",
            Some("staging"),
        ));
        let expected_target = EditTabTarget::new_create("Deployment", Some("staging".to_string()));
        assert_eq!(
            tabs.active_tab(),
            Some(crate::navigation::WorkspaceTab::Edit(
                expected_target.clone()
            ))
        );
        let entry = edit_tabs.get(&expected_target).expect("create tab entry");
        assert!(entry.session.is_create());
        assert_eq!(entry.session.status, views::edit::EditTabStatus::Ready);
        assert_eq!(entry.session.create_namespace.as_deref(), Some("staging"));
        assert!(entry.session.form_model.is_some());

        assert!(
            !open_create_tab_in_state(&mut tabs, &mut edit_tabs, "Node", None),
            "non-creatable Node kind should return false"
        );
    }

    #[test]
    fn test_open_create_tab_in_state_for_networking_and_scaling_kinds() {
        let mut tabs = WorkspaceTabsState::new();
        tabs.activate_cluster("prod");
        let mut edit_tabs = HashMap::new();

        for kind in [
            "Service",
            "Ingress",
            "NetworkPolicy",
            "HorizontalPodAutoscaler",
        ] {
            assert!(
                open_create_tab_in_state(&mut tabs, &mut edit_tabs, kind, Some("payments")),
                "{kind} must open a local Create tab"
            );
            let expected_target = EditTabTarget::new_create(kind, Some("payments".to_string()));
            assert_eq!(
                tabs.active_tab(),
                Some(crate::navigation::WorkspaceTab::Edit(
                    expected_target.clone()
                ))
            );
            let entry = edit_tabs
                .get(&expected_target)
                .unwrap_or_else(|| unreachable!("create tab entry for {kind}"));
            assert!(entry.session.is_create());
            assert_eq!(entry.session.status, views::edit::EditTabStatus::Ready);
            assert_eq!(entry.session.create_namespace.as_deref(), Some("payments"));
        }
    }

    #[test]
    fn test_open_create_tab_in_state_for_config_storage_and_cluster_kinds() {
        let mut tabs = WorkspaceTabsState::new();
        tabs.activate_cluster("prod");
        let mut edit_tabs = HashMap::new();

        for kind in ["ConfigMap", "Secret", "PersistentVolumeClaim"] {
            assert!(
                open_create_tab_in_state(&mut tabs, &mut edit_tabs, kind, Some("platform")),
                "{kind} must open a local Create tab with namespace"
            );
            let expected_target = EditTabTarget::new_create(kind, Some("platform".to_string()));
            let entry = edit_tabs
                .get(&expected_target)
                .unwrap_or_else(|| unreachable!("create tab entry for {kind}"));
            assert!(entry.session.is_create());
            assert_eq!(entry.session.status, views::edit::EditTabStatus::Ready);
            assert_eq!(entry.session.create_namespace.as_deref(), Some("platform"));
        }

        for kind in ["PersistentVolume", "StorageClass", "Namespace"] {
            assert!(
                open_create_tab_in_state(&mut tabs, &mut edit_tabs, kind, None),
                "{kind} must open a local Create tab without namespace"
            );
            let expected_target = EditTabTarget::new_create(kind, None);
            let entry = edit_tabs
                .get(&expected_target)
                .unwrap_or_else(|| unreachable!("create tab entry for {kind}"));
            assert!(entry.session.is_create());
            assert_eq!(entry.session.status, views::edit::EditTabStatus::Ready);
            assert_eq!(entry.session.create_namespace, None);
        }
    }

    #[test]
    fn test_open_create_tab_in_state_for_multi_kind_views() {
        let mut tabs = WorkspaceTabsState::new();
        tabs.activate_cluster("prod");
        let mut edit_tabs = HashMap::new();

        for kind in ["ResourceQuota", "LimitRange"] {
            assert!(
                open_create_tab_in_state(&mut tabs, &mut edit_tabs, kind, Some("quotas")),
                "{kind} must open a local Create tab with namespace"
            );
            let expected_target = EditTabTarget::new_create(kind, Some("quotas".to_string()));
            let entry = edit_tabs
                .get(&expected_target)
                .unwrap_or_else(|| unreachable!("create tab entry for {kind}"));
            assert!(entry.session.is_create());
            assert_eq!(entry.session.status, views::edit::EditTabStatus::Ready);
            assert_eq!(entry.session.create_namespace.as_deref(), Some("quotas"));
        }

        for kind in [
            "MutatingWebhookConfiguration",
            "ValidatingWebhookConfiguration",
        ] {
            assert!(
                open_create_tab_in_state(&mut tabs, &mut edit_tabs, kind, None),
                "{kind} must open a local Create tab without namespace"
            );
            let expected_target = EditTabTarget::new_create(kind, None);
            let entry = edit_tabs
                .get(&expected_target)
                .unwrap_or_else(|| unreachable!("create tab entry for {kind}"));
            assert!(entry.session.is_create());
            assert_eq!(entry.session.status, views::edit::EditTabStatus::Ready);
            assert_eq!(entry.session.create_namespace, None);
        }
    }

    #[test]
    fn test_resource_created_event_transitions_create_tab_to_edit_tab_and_emits_success_toast() {
        let mut tabs = WorkspaceTabsState::new();
        tabs.activate_cluster("prod");
        let mut edit_tabs = HashMap::new();
        assert!(open_create_tab_in_state(
            &mut tabs,
            &mut edit_tabs,
            "Deployment",
            Some("staging"),
        ));

        let create_target = EditTabTarget::new_create("Deployment", Some("staging".to_string()));
        let entry = edit_tabs.get_mut(&create_target).expect("create entry");
        entry.session.update_create_name("api-web".to_string());
        entry.session.begin_save(99).expect("begin create save");

        let mut resources = WorkspaceResourcesState::default();
        let _ = resources.deployments.begin_load_for_cluster("prod");
        let mut drawer = ResourceDrawerState::default();
        let mut toast = ActionToastState::default();

        let created = serde_json::json!({
            "apiVersion": "apps/v1",
            "kind": "Deployment",
            "metadata": {
                "name": "api-web",
                "namespace": "staging",
                "uid": "uid-1",
                "resourceVersion": "10"
            },
            "spec": { "replicas": 1 }
        });
        let created_yaml =
            orbit_core::kubernetes::raw::format_raw_resource_yaml(&created).expect("yaml");
        let event = ClusterBridgeEvent::ResourceCreated {
            cluster_id: "prod".to_string(),
            request_id: 99,
            kind: "Deployment".to_string(),
            namespace: Some("staging".to_string()),
            name: "api-web".to_string(),
            raw_json: created,
            yaml: created_yaml,
            message: "Created Deployment 'staging/api-web'.".to_string(),
        };

        let (toast_info, cmds) = apply_edit_bridge_event(
            &mut tabs,
            &mut edit_tabs,
            &mut resources,
            &mut drawer,
            &mut toast,
            Some("prod"),
            &event,
        )
        .expect("event handled");

        assert!(matches!(toast_info, Some((_, ActionToastKind::Success))));
        assert!(
            cmds.iter()
                .any(|c| matches!(c, ClusterBridgeCommand::LoadDeployments { .. })),
            "expected Deployment list refresh command"
        );

        let expected_edit_target =
            EditTabTarget::new_edit("Deployment", Some("staging".to_string()), "api-web");
        assert!(!edit_tabs.contains_key(&create_target));
        let transitioned = edit_tabs
            .get(&expected_edit_target)
            .expect("transitioned edit entry");
        assert!(!transitioned.session.is_create());
        assert_eq!(transitioned.session.target, expected_edit_target);
        assert!(!transitioned.session.is_dirty());
        assert_eq!(
            tabs.active_tab(),
            Some(crate::navigation::WorkspaceTab::Edit(expected_edit_target))
        );
    }

    #[test]
    fn test_resource_create_failed_event_keeps_create_tab_open_with_error() {
        let mut tabs = WorkspaceTabsState::new();
        tabs.activate_cluster("prod");
        let mut edit_tabs = HashMap::new();
        assert!(open_create_tab_in_state(
            &mut tabs,
            &mut edit_tabs,
            "Pod",
            Some("default"),
        ));

        let create_target = EditTabTarget::new_create("Pod", Some("default".to_string()));
        let entry = edit_tabs.get_mut(&create_target).expect("create entry");
        entry.session.update_create_name("bad-pod".to_string());
        entry.session.begin_save(101).expect("begin create save");

        let mut resources = WorkspaceResourcesState::default();
        let mut drawer = ResourceDrawerState::default();
        let mut toast = ActionToastState::default();

        let event = ClusterBridgeEvent::ResourceCreateFailed {
            cluster_id: "prod".to_string(),
            request_id: 101,
            kind: "Pod".to_string(),
            namespace: Some("default".to_string()),
            message: "pods \"bad-pod\" already exists".to_string(),
        };

        let (toast_info, cmds) = apply_edit_bridge_event(
            &mut tabs,
            &mut edit_tabs,
            &mut resources,
            &mut drawer,
            &mut toast,
            Some("prod"),
            &event,
        )
        .expect("event handled");

        assert!(matches!(toast_info, Some((_, ActionToastKind::Error))));
        assert!(cmds.is_empty());
        let session = &edit_tabs
            .get(&create_target)
            .expect("create tab remains open")
            .session;
        assert!(session.is_create());
        assert_eq!(session.status, views::edit::EditTabStatus::Ready);
        assert_eq!(session.create_name, "bad-pod");
        assert!(
            session
                .inline_error
                .as_deref()
                .is_some_and(|e| e.contains("already exists"))
        );
    }

    #[test]
    fn test_open_clone_tab_in_state_dispatches_load_and_deduplicates() {
        let mut tabs = WorkspaceTabsState::new();
        tabs.activate_cluster("prod");
        let mut edit_tabs = HashMap::new();
        let mut next_request_id = 1;

        let cmd = open_clone_tab_in_state(
            &mut tabs,
            &mut edit_tabs,
            &mut next_request_id,
            Some("prod"),
            "Deployment",
            Some("default"),
            "web",
        );
        assert_eq!(
            cmd,
            Some(ClusterBridgeCommand::LoadResourceForEdit {
                cluster_id: "prod".to_string(),
                request_id: 1,
                kind: "Deployment".to_string(),
                namespace: Some("default".to_string()),
                name: "web".to_string(),
            })
        );
        assert_eq!(next_request_id, 2);

        let target = EditTabTarget::new_clone("Deployment", Some("default".to_string()), "web");
        assert!(edit_tabs.contains_key(&target));
        assert_eq!(
            tabs.active_tab(),
            Some(crate::navigation::WorkspaceTab::Edit(target))
        );

        // Deduplicates on second call
        let second = open_clone_tab_in_state(
            &mut tabs,
            &mut edit_tabs,
            &mut next_request_id,
            Some("prod"),
            "Deployment",
            Some("default"),
            "web",
        );
        assert!(second.is_none());
        assert_eq!(next_request_id, 2);

        // Rejects non-creatable kind (Node)
        let node_cmd = open_clone_tab_in_state(
            &mut tabs,
            &mut edit_tabs,
            &mut next_request_id,
            Some("prod"),
            "Node",
            None,
            "node-1",
        );
        assert!(node_cmd.is_none());
        assert_eq!(edit_tabs.len(), 1);
    }

    #[test]
    fn test_apply_edit_bridge_event_populates_clone_tab_and_creates_resource() {
        let mut tabs = WorkspaceTabsState::new();
        tabs.activate_cluster("prod");
        let mut edit_tabs = HashMap::new();
        let mut next_request_id = 10;

        let _ = open_clone_tab_in_state(
            &mut tabs,
            &mut edit_tabs,
            &mut next_request_id,
            Some("prod"),
            "Deployment",
            Some("default"),
            "web",
        )
        .expect("load command");

        let clone_target =
            EditTabTarget::new_clone("Deployment", Some("default".to_string()), "web");
        let mut resources = WorkspaceResourcesState::default();
        let _ = resources.deployments.begin_load_for_cluster("prod");
        let mut drawer = ResourceDrawerState::default();
        let mut toast = ActionToastState::default();

        let source_raw = serde_json::json!({
            "apiVersion": "apps/v1",
            "kind": "Deployment",
            "metadata": {
                "name": "web",
                "namespace": "default",
                "uid": "uid-source",
                "resourceVersion": "55"
            },
            "spec": { "replicas": 2 },
            "status": { "readyReplicas": 2 }
        });
        let source_yaml =
            orbit_core::kubernetes::raw::format_raw_resource_yaml(&source_raw).expect("yaml");
        let loaded_event = ClusterBridgeEvent::ResourceForEditLoaded {
            cluster_id: "prod".to_string(),
            request_id: 10,
            kind: "Deployment".to_string(),
            namespace: Some("default".to_string()),
            name: "web".to_string(),
            raw_json: source_raw,
            yaml: source_yaml,
        };

        apply_edit_bridge_event(
            &mut tabs,
            &mut edit_tabs,
            &mut resources,
            &mut drawer,
            &mut toast,
            Some("prod"),
            &loaded_event,
        )
        .expect("loaded event handled");

        let entry = edit_tabs.get_mut(&clone_target).expect("clone entry");
        assert_eq!(entry.session.status, views::edit::EditTabStatus::Ready);
        assert_eq!(entry.session.create_name, "web-copy");
        assert!(!entry.session.yaml_content.contains("uid-source"));
        assert!(!entry.session.yaml_content.contains("status:"));
        let payload = entry.session.begin_save(11).expect("begin create save");
        assert_eq!(payload["metadata"]["name"], "web-copy");

        let created = serde_json::json!({
            "apiVersion": "apps/v1",
            "kind": "Deployment",
            "metadata": { "name": "web-copy", "namespace": "default", "resourceVersion": "1" },
            "spec": { "replicas": 2 }
        });
        let created_yaml =
            orbit_core::kubernetes::raw::format_raw_resource_yaml(&created).expect("yaml");
        let created_event = ClusterBridgeEvent::ResourceCreated {
            cluster_id: "prod".to_string(),
            request_id: 11,
            kind: "Deployment".to_string(),
            namespace: Some("default".to_string()),
            name: "web-copy".to_string(),
            raw_json: created,
            yaml: created_yaml,
            message: "Created Deployment 'default/web-copy'.".to_string(),
        };

        let (toast_info, cmds) = apply_edit_bridge_event(
            &mut tabs,
            &mut edit_tabs,
            &mut resources,
            &mut drawer,
            &mut toast,
            Some("prod"),
            &created_event,
        )
        .expect("created event handled");

        assert!(matches!(toast_info, Some((_, ActionToastKind::Success))));
        assert!(
            cmds.iter()
                .any(|c| matches!(c, ClusterBridgeCommand::LoadDeployments { .. }))
        );
        let expected_edit =
            EditTabTarget::new_edit("Deployment", Some("default".to_string()), "web-copy");
        assert!(!edit_tabs.contains_key(&clone_target));
        assert!(edit_tabs.contains_key(&expected_edit));
        assert_eq!(
            tabs.active_tab(),
            Some(crate::navigation::WorkspaceTab::Edit(expected_edit))
        );
    }

    #[test]
    fn test_apply_edit_bridge_event_marks_clone_tab_load_failed() {
        let mut tabs = WorkspaceTabsState::new();
        tabs.activate_cluster("prod");
        let mut edit_tabs = HashMap::new();
        let mut next_request_id = 20;

        let _ = open_clone_tab_in_state(
            &mut tabs,
            &mut edit_tabs,
            &mut next_request_id,
            Some("prod"),
            "Service",
            Some("default"),
            "api",
        )
        .expect("load command");

        let clone_target = EditTabTarget::new_clone("Service", Some("default".to_string()), "api");
        let mut resources = WorkspaceResourcesState::default();
        let mut drawer = ResourceDrawerState::default();
        let mut toast = ActionToastState::default();

        let failed_event = ClusterBridgeEvent::ResourceForEditLoadFailed {
            cluster_id: "prod".to_string(),
            request_id: 20,
            kind: "Service".to_string(),
            namespace: Some("default".to_string()),
            name: "api".to_string(),
            message: "forbidden".to_string(),
        };

        apply_edit_bridge_event(
            &mut tabs,
            &mut edit_tabs,
            &mut resources,
            &mut drawer,
            &mut toast,
            Some("prod"),
            &failed_event,
        )
        .expect("failed event handled");

        let entry = edit_tabs.get(&clone_target).expect("clone entry");
        assert_eq!(
            entry.session.status,
            views::edit::EditTabStatus::LoadError("forbidden".to_string())
        );
    }

    #[test]
    fn test_drawer_target_matches_watch_kind_events() {
        let pod = ResourceDrawerTarget::Pod {
            name: "api-0".to_string(),
            namespace: "default".to_string(),
        };
        let dep = ResourceDrawerTarget::Deployment {
            name: "api".to_string(),
            namespace: "default".to_string(),
        };
        let ns = ResourceDrawerTarget::Namespace {
            name: "default".to_string(),
        };
        assert!(drawer_target_matches_watch_kind(
            &pod,
            WatchResourceKind::Events
        ));
        assert!(drawer_target_matches_watch_kind(
            &dep,
            WatchResourceKind::Events
        ));
        assert!(!drawer_target_matches_watch_kind(
            &ns,
            WatchResourceKind::Events
        ));
    }

    #[test]
    fn test_refresh_commands_for_rbac_kinds() {
        let mut resources =
            WorkspaceResourcesState::from_config(&orbit_core::config::OrbitConfig::default());
        resources.list_views.service_accounts.cluster_id = Some("c1".to_string());
        resources.list_views.service_accounts.status =
            crate::state::ServiceAccountsLoadStatus::Loaded;
        resources.list_views.roles.cluster_id = Some("c1".to_string());
        resources.list_views.roles.status = crate::state::RolesLoadStatus::Loaded;
        resources.list_views.role_bindings.cluster_id = Some("c1".to_string());
        resources.list_views.role_bindings.status = crate::state::RoleBindingsLoadStatus::Loaded;
        resources.list_views.cluster_roles.cluster_id = Some("c1".to_string());
        resources.list_views.cluster_roles.status = crate::state::ClusterRolesLoadStatus::Loaded;
        resources.list_views.cluster_role_bindings.cluster_id = Some("c1".to_string());
        resources.list_views.cluster_role_bindings.status =
            crate::state::ClusterRoleBindingsLoadStatus::Loaded;

        let sa_cmds = refresh_commands_for_resource_kind(&mut resources, "ServiceAccount");
        assert!(matches!(
            sa_cmds.as_slice(),
            [ClusterBridgeCommand::LoadServiceAccounts { .. }]
        ));
        let role_cmds = refresh_commands_for_resource_kind(&mut resources, "Role");
        assert!(matches!(
            role_cmds.as_slice(),
            [ClusterBridgeCommand::LoadRoles { .. }]
        ));
        let rb_cmds = refresh_commands_for_resource_kind(&mut resources, "RoleBinding");
        assert!(matches!(
            rb_cmds.as_slice(),
            [ClusterBridgeCommand::LoadRoleBindings { .. }]
        ));
        let cr_cmds = refresh_commands_for_resource_kind(&mut resources, "ClusterRole");
        assert!(matches!(
            cr_cmds.as_slice(),
            [ClusterBridgeCommand::LoadClusterRoles { .. }]
        ));
        let crb_cmds = refresh_commands_for_resource_kind(&mut resources, "ClusterRoleBinding");
        assert!(matches!(
            crb_cmds.as_slice(),
            [ClusterBridgeCommand::LoadClusterRoleBindings { .. }]
        ));
    }
}
