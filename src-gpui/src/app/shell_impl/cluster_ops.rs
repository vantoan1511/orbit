use gpui::{
    App, Bounds, Context, SharedString, Window, WindowBounds, WindowDecorations, WindowOptions, px,
    size,
};

use super::super::*;
use crate::components::{
    InlineEditCommit, InlineEditViewProps, MACOS_TRAFFIC_LIGHT_Y, clear_text_input,
    focus_and_select_all_text_input,
};
use crate::navigation::WorkspaceView;
use crate::shell::coordinator::*;
use crate::state::{
    ClusterBridgeCommand, ClusterConnectionState, EventsLoadStatus, NamespaceLoadStatus,
    PortForwardsLoadStatus, WorkspaceResourcesState,
};
use crate::theme::{OrbitTheme, ThemePreset};

impl OrbitShell {
    pub(crate) fn active_cluster_id(&self) -> Option<&str> {
        self.state.active_cluster_id.as_deref()
    }

    pub(crate) fn is_active_view_loading(&self) -> bool {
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
                service_accounts: self.resources.list_views.service_accounts.status
                    == crate::state::ServiceAccountsLoadStatus::Loading,
                roles: self.resources.list_views.roles.status
                    == crate::state::RolesLoadStatus::Loading,
                role_bindings: self.resources.list_views.role_bindings.status
                    == crate::state::RoleBindingsLoadStatus::Loading,
                cluster_roles: self.resources.list_views.cluster_roles.status
                    == crate::state::ClusterRolesLoadStatus::Loading,
                cluster_role_bindings: self.resources.list_views.cluster_role_bindings.status
                    == crate::state::ClusterRoleBindingsLoadStatus::Loading,
                nodes: self.resources.nodes.status == crate::state::NodesLoadStatus::Loading,
                events: self.resources.events.status == EventsLoadStatus::Loading,
            },
        )
    }

    pub(crate) fn refresh_workspace(&mut self, cx: &mut Context<Self>) {
        self.dispatch_command(ClusterBridgeCommand::RefreshClusters);
        if let ClusterConnectionState::Connected { cluster_id, .. } = &self.state.connection_state {
            if let Some(cmd) = self.resources.overview.begin_refresh() {
                self.dispatch_command(cmd);
            }
            if let Some(cmd) = self.resources.overview.begin_telemetry_load() {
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
            if self.sidebar.active_view == WorkspaceView::HelmReleases
                || self.resources.helm_releases.cluster_id.is_some()
            {
                let selected = self
                    .resources
                    .namespaces
                    .view_filter(WorkspaceView::HelmReleases)
                    .selected;
                let namespaces = if selected.is_empty() {
                    None
                } else {
                    Some(selected.to_vec())
                };
                let cmd = self
                    .resources
                    .helm_releases
                    .begin_load_for_cluster(cluster_id, namespaces);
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

    pub(crate) fn park_active_cluster_workspace(&mut self) {
        let Some(active_id) = self.state.active_cluster_id.clone() else {
            return;
        };
        if !self.state.is_connected(&active_id) {
            return;
        }
        let shared_selected_ns = self.resources.namespaces.selected_by_view.clone();
        let mut fresh_resources = WorkspaceResourcesState::default();
        fresh_resources.namespaces.selected_by_view = shared_selected_ns;

        let parked = CachedClusterWorkspace {
            resources: std::mem::replace(&mut self.resources, fresh_resources),
            log_tabs: std::mem::take(&mut self.log_tabs),
            edit_tabs: std::mem::take(&mut self.edit_tabs),
            drawer: std::mem::take(&mut self.drawer),
            active_view: self.sidebar.active_view,
        };
        self.cached_clusters.insert(active_id, parked);
    }

    pub(crate) fn restore_cached_cluster_workspace(&mut self, cluster_id: &str) -> bool {
        let Some(mut cached) = self.cached_clusters.remove(cluster_id) else {
            return false;
        };
        let shared_selected_ns = self.resources.namespaces.selected_by_view.clone();
        // Preserve namespace selections for all clusters (incoming cached cluster may be stale
        // for keys updated while it was parked).
        for (key, value) in shared_selected_ns {
            cached.resources.namespaces.selected_by_view.insert(key, value);
        }
        self.resources = cached.resources;
        self.log_tabs = cached.log_tabs;
        self.edit_tabs = cached.edit_tabs;
        self.drawer = cached.drawer;
        let restored_view = self
            .tabs
            .activate_cluster(cluster_id)
            .unwrap_or(cached.active_view);
        self.sidebar.on_cluster_connected();
        self.sidebar.sync_for_view(Some(restored_view));
        self.pending_dock_focus_tab = self.tabs.active_tab();
        true
    }

    pub(crate) fn evict_cluster_workspace(&mut self, cluster_id: &str, cx: &mut Context<Self>) {
        self.cached_clusters.remove(cluster_id);
        self.docks.remove(cluster_id);
        self.state.remove_connected_cluster(cluster_id);
        self.tabs.strip_ephemeral_tabs_for_cluster(cluster_id);
        self.close_pod_terminals_for_cluster(Some(cluster_id), cx);
    }

    pub(crate) fn select_cluster(&mut self, cluster_id: &str, cx: &mut Context<Self>) {
        self.inline_edit.cancel();
        if self.state.active_cluster_id.as_deref() == Some(cluster_id)
            && matches!(
                self.state.connection_state,
                ClusterConnectionState::Connected { .. }
            )
        {
            self.state.close_dropdown();
            cx.notify();
            return;
        }

        // Park the currently active connected cluster before switching away.
        self.park_active_cluster_workspace();

        if self.state.is_connected(cluster_id)
            && self.cached_clusters.contains_key(cluster_id)
        {
            self.restore_cached_cluster_workspace(cluster_id);
            self.safe_mode.on_cluster_changed(Some(cluster_id));
            if let Some(cmd) = self.state.begin_instant_switch(cluster_id) {
                self.dispatch_command(cmd);
            }
        } else {
            // Preserve shared persisted namespace selections when starting a cold connect.
            let shared_selected_ns = self.resources.namespaces.selected_by_view.clone();
            self.resources = WorkspaceResourcesState::default();
            self.resources.namespaces.selected_by_view = shared_selected_ns;
            self.log_tabs.clear();
            self.edit_tabs.clear();
            self.drawer.reset_for_context_change();
            self.safe_mode.on_cluster_changed(Some(cluster_id));
            if let Some(cmd) = self.state.begin_switch(cluster_id) {
                self.dispatch_command(cmd);
            }
        }

        self.resources.namespaces.close_all_dropdowns();
        self.namespace_search_inputs.clear();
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
        if !self.guard_safe_mode_action(format!("Scale {kind} \"{name}\""), cx) {
            return;
        }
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
        if !self.guard_safe_mode_action(format!("Update image on {kind} \"{name}\""), cx) {
            return;
        }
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
                if !self.guard_safe_mode_action(
                    format!("Scale {} \"{}\"", target.kind, target.name),
                    cx,
                ) {
                    return;
                }
                if let Some(cluster_id) = self.state.active_cluster_id.clone() {
                    self.resources.apply_optimistic_scale(
                        &cluster_id,
                        &target.kind,
                        &target.namespace,
                        &target.name,
                        replicas,
                    );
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
                if !self.guard_safe_mode_action(
                    format!("Update image on {} \"{}\"", target.kind, target.name),
                    cx,
                ) {
                    return;
                }
                if let Some(cluster_id) = self.state.active_cluster_id.clone() {
                    self.resources.apply_optimistic_image_update(
                        &cluster_id,
                        &target.kind,
                        &target.namespace,
                        &target.name,
                        &container_name,
                        &image,
                    );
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

    pub(crate) fn finish_inline_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
                        shell
                            .begin_inline_replicas_edit(kind, namespace, name, desired, window, cx);
                    });
                },
            ),
            on_begin_image: std::rc::Rc::new(
                move |kind, namespace, name, containers, images, window, cx| {
                    image_entity.update(cx, |shell, cx| {
                        shell.begin_inline_image_edit(
                            kind, namespace, name, containers, images, window, cx,
                        );
                    });
                },
            ),
        }
    }

    pub(crate) fn reconnect_cluster(&mut self, cx: &mut Context<Self>) {
        if let Some(cmd) = self.state.begin_reconnect() {
            self.dispatch_command(cmd);
        }
        self.resources.namespaces.close_all_dropdowns();
        self.namespace_search_inputs.clear();
        cx.notify();
    }

    pub(crate) fn disconnect_cluster(&mut self, cx: &mut Context<Self>) {
        let target_id = self
            .active_cluster_id()
            .map(str::to_string)
            .or_else(|| match &self.state.connection_state {
                ClusterConnectionState::Connecting { cluster_id, .. }
                | ClusterConnectionState::Unreachable { cluster_id, .. } => {
                    Some(cluster_id.clone())
                }
                ClusterConnectionState::Error { cluster_id, .. } => cluster_id.clone(),
                _ => None,
            });
        if let Some(id) = target_id {
            self.disconnect_cluster_by_id(&id, cx);
        }
    }

    pub(crate) fn disconnect_cluster_by_id(&mut self, cluster_id: &str, cx: &mut Context<Self>) {
        let was_active = self.state.active_cluster_id.as_deref() == Some(cluster_id)
            || matches!(
                &self.state.connection_state,
                ClusterConnectionState::Connecting { cluster_id: cid, .. }
                    | ClusterConnectionState::Unreachable { cluster_id: cid, .. }
                    if cid == cluster_id
            )
            || matches!(
                &self.state.connection_state,
                ClusterConnectionState::Error { cluster_id: Some(cid), .. }
                    if cid == cluster_id
            );

        self.evict_cluster_workspace(cluster_id, cx);

        let Some((cmd, next_active)) = self.state.begin_disconnect_cluster(cluster_id) else {
            return;
        };
        self.dispatch_command(cmd);

        if !was_active {
            // Disconnecting a background cluster leaves the active workspace untouched.
            cx.notify();
            return;
        }

        if let Some(next_id) = next_active {
            let shared_selected_ns = self.resources.namespaces.selected_by_view.clone();
            self.resources = WorkspaceResourcesState::default();
            self.resources.namespaces.selected_by_view = shared_selected_ns;
            self.log_tabs.clear();
            self.edit_tabs.clear();
            self.drawer.reset_for_context_change();
            self.restore_cached_cluster_workspace(&next_id);
            self.safe_mode.on_cluster_changed(Some(&next_id));
        } else {
            self.safe_mode.on_cluster_changed(None);
            reset_all_workspace_states_for_disconnect(&mut self.resources);
            self.log_tabs.clear();
            self.edit_tabs.clear();
            self.tabs.clear_active_cluster();
            self.drawer.reset_for_context_change();
            self.sidebar.on_cluster_disconnected();
            self.pending_dock_focus_tab = None;
        }
        self.resources.namespaces.close_all_dropdowns();
        self.namespace_search_inputs.clear();
        self.context_menu.close();
        self.pending_stop_all_port_forwards = None;
        cx.notify();
    }

    pub(crate) fn select_theme_preset(
        &mut self,
        preset: ThemePreset,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let previous_preset = OrbitTheme::get(cx).preset;
        if preset == previous_preset {
            return;
        }
        self.optimistic_settings.begin_theme_preset(previous_preset);
        self.pending_theme_rollback = None;
        let updated = OrbitTheme::get(cx).with_preset(preset);
        self.apply_shell_theme(updated, window, cx);
        self.settings_error = None;
        self.dispatch_command(ClusterBridgeCommand::SaveThemePreset {
            preset: preset.id().to_string(),
        });
        cx.notify();
    }

    pub(crate) fn ensure_wallpaper_backdrop_loaded(&mut self, cx: &mut gpui::App) {
        if !self.wallpaper_load_attempted {
            self.wallpaper_load_attempted = true;
            self.wallpaper_backdrop = orbit_ui::load_system_wallpaper_backdrop(cx);
        }
    }

    pub(crate) fn apply_shell_theme(
        &mut self,
        updated: OrbitTheme,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        if updated.glass_background == orbit_ui::GlassBackgroundMode::Wallpaper {
            self.ensure_wallpaper_backdrop_loaded(cx);
        }
        let has_wallpaper = self.wallpaper_backdrop.is_some();
        self.applied_glass_background = Some(
            crate::theme::ui_bridge::effective_window_backdrop_mode(
                updated.glass_background,
                has_wallpaper,
            ),
        );
        apply_theme_with_backdrop(updated, has_wallpaper, window, cx);
    }

    pub(crate) fn sync_glass_backdrop(&mut self, window: &mut Window, cx: &mut gpui::App) {
        let mode = OrbitTheme::get(cx).glass_background;
        if mode == orbit_ui::GlassBackgroundMode::Wallpaper {
            self.ensure_wallpaper_backdrop_loaded(cx);
        }
        let effective_bg = crate::theme::ui_bridge::effective_window_backdrop_mode(
            mode,
            self.wallpaper_backdrop.is_some(),
        );
        if self.applied_glass_background != Some(effective_bg) {
            effective_bg.apply_to_window(window);
            self.applied_glass_background = Some(effective_bg);
        }
    }

    pub fn set_glass_background(
        &mut self,
        mode: orbit_ui::GlassBackgroundMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let updated = OrbitTheme::get(cx).with_glass_background(mode);
        self.apply_shell_theme(updated, window, cx);
        cx.notify();
    }

    pub fn set_glass_config(
        &mut self,
        config: orbit_ui::GlassConfig,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let updated = OrbitTheme::get(cx).with_glass_config(config);
        self.apply_shell_theme(updated, window, cx);
        cx.notify();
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
}
