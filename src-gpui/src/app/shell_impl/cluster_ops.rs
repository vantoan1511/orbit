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
    PortForwardsLoadStatus,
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

    pub(crate) fn select_cluster(&mut self, cluster_id: &str, cx: &mut Context<Self>) {
        self.inline_edit.cancel();
        self.safe_mode.on_cluster_changed(Some(cluster_id));
        if let Some(cmd) = self.state.begin_switch(cluster_id) {
            self.dispatch_command(cmd);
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
        self.safe_mode.on_cluster_changed(None);
        let disconnected_id = self.active_cluster_id().map(str::to_string);
        if let Some(cmd) = disconnect_cluster_with_state(
            &mut self.state,
            &mut self.sidebar,
            &mut self.resources,
            &mut self.tabs,
            &mut self.drawer,
        ) {
            self.dispatch_command(cmd);
        }
        if let Some(cluster_id) = disconnected_id {
            self.docks.remove(&cluster_id);
        }
        self.pending_dock_focus_tab = None;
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
        apply_theme(updated, window, cx);
        self.settings_error = None;
        self.dispatch_command(ClusterBridgeCommand::SaveThemePreset {
            preset: preset.id().to_string(),
        });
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
