use std::rc::Rc;

use gpui::component::Sizable as _;
use gpui::{AnyElement, App, Context, SharedString, Window, div, prelude::*};

use crate::components::{
    DrawerEventsLoadStatus, PodDiagnosticsCardCallbacks, ResourceDrawerProps, ResourceDrawerTabDef,
    ResourceDrawerTabId, ResourceDrawerTarget, YamlLoadStatus, YamlViewerProps,
    render_pod_diagnostics_card, render_relationships_section, render_resource_drawer,
    render_yaml_viewer,
};
use crate::theme::OrbitTheme;
use crate::{OrbitShell, views};

type DrawerTargetContent = (
    SharedString,
    SharedString,
    Option<SharedString>,
    Option<SharedString>,
    Option<SharedString>,
    Vec<ResourceDrawerTabDef>,
    AnyElement,
);

impl OrbitShell {
    pub(crate) fn open_resource_drawer(
        &mut self,
        target: ResourceDrawerTarget,
        initial_tab: ResourceDrawerTabId,
        cx: &mut Context<Self>,
    ) {
        let cluster_id = self.active_cluster_id().map(str::to_string);
        self.active_shell_drawer.close();
        if let Some(cmd) = self
            .drawer
            .open_or_switch(cluster_id.as_deref(), target, initial_tab)
        {
            self.dispatch_command(cmd);
        }
        if let Some(cmd) = self.drawer.ensure_events_loaded(cluster_id.as_deref()) {
            self.dispatch_command(cmd);
        }
        if let Some(cmd) = self.drawer.ensure_context_loaded(cluster_id.as_deref()) {
            self.dispatch_command(cmd);
        }
        cx.notify();
    }

    pub(crate) fn navigate_drawer_to_related_target(
        &mut self,
        target: ResourceDrawerTarget,
        cx: &mut Context<Self>,
    ) {
        let cluster_id = self.active_cluster_id().map(str::to_string);
        if let Some(cid) = cluster_id.as_deref()
            && let Some(load_cmd) = self.ensure_target_kind_loaded(&target, cid)
        {
            self.dispatch_command(load_cmd);
        }
        let cmds = self
            .drawer
            .navigate_to_related_target(cluster_id.as_deref(), target);
        for cmd in cmds {
            self.dispatch_command(cmd);
        }
        cx.notify();
    }

    pub(crate) fn navigate_drawer_back(&mut self, cx: &mut Context<Self>) {
        let cluster_id = self.active_cluster_id().map(str::to_string);
        let cmds = self.drawer.navigate_back(cluster_id.as_deref());
        for cmd in cmds {
            self.dispatch_command(cmd);
        }
        cx.notify();
    }

    fn retry_drawer_context(&mut self, cx: &mut Context<Self>) {
        let cluster_id = self.active_cluster_id().map(str::to_string);
        if let Some(cmd) = self.drawer.retry_context(cluster_id.as_deref()) {
            self.dispatch_command(cmd);
        }
        cx.notify();
    }

    fn is_target_kind_idle_or_loading(&self, target: &ResourceDrawerTarget) -> bool {
        use crate::state::{
            ClusterRoleBindingsLoadStatus, ClusterRolesLoadStatus, ConfigMapsLoadStatus,
            CronJobsLoadStatus, DaemonSetsLoadStatus, DeploymentsLoadStatus, IngressesLoadStatus,
            JobsLoadStatus, PersistentVolumeClaimsLoadStatus, PodsLoadStatus,
            ReplicaSetsLoadStatus, RoleBindingsLoadStatus, RolesLoadStatus, SecretsLoadStatus,
            ServiceAccountsLoadStatus, ServicesLoadStatus, StatefulSetsLoadStatus,
        };
        match target {
            ResourceDrawerTarget::Pod { .. } => matches!(
                self.resources.pods.status,
                PodsLoadStatus::Idle | PodsLoadStatus::Loading
            ),
            ResourceDrawerTarget::Deployment { .. } => matches!(
                self.resources.deployments.status,
                DeploymentsLoadStatus::Idle | DeploymentsLoadStatus::Loading
            ),
            ResourceDrawerTarget::ReplicaSet { .. } => matches!(
                self.resources.replicasets.status,
                ReplicaSetsLoadStatus::Idle | ReplicaSetsLoadStatus::Loading
            ),
            ResourceDrawerTarget::StatefulSet { .. } => matches!(
                self.resources.statefulsets.status,
                StatefulSetsLoadStatus::Idle | StatefulSetsLoadStatus::Loading
            ),
            ResourceDrawerTarget::DaemonSet { .. } => matches!(
                self.resources.daemonsets.status,
                DaemonSetsLoadStatus::Idle | DaemonSetsLoadStatus::Loading
            ),
            ResourceDrawerTarget::Job { .. } => matches!(
                self.resources.jobs.status,
                JobsLoadStatus::Idle | JobsLoadStatus::Loading
            ),
            ResourceDrawerTarget::CronJob { .. } => matches!(
                self.resources.cronjobs.status,
                CronJobsLoadStatus::Idle | CronJobsLoadStatus::Loading
            ),
            ResourceDrawerTarget::Service { .. } => matches!(
                self.resources.services.status,
                ServicesLoadStatus::Idle | ServicesLoadStatus::Loading
            ),
            ResourceDrawerTarget::Ingress { .. } => matches!(
                self.resources.ingresses.status,
                IngressesLoadStatus::Idle | IngressesLoadStatus::Loading
            ),
            ResourceDrawerTarget::ConfigMap { .. } => matches!(
                self.resources.configmaps.status,
                ConfigMapsLoadStatus::Idle | ConfigMapsLoadStatus::Loading
            ),
            ResourceDrawerTarget::Secret { .. } => matches!(
                self.resources.secrets.status,
                SecretsLoadStatus::Idle | SecretsLoadStatus::Loading
            ),
            ResourceDrawerTarget::PersistentVolumeClaim { .. } => matches!(
                self.resources.persistent_volume_claims.status,
                PersistentVolumeClaimsLoadStatus::Idle
                    | PersistentVolumeClaimsLoadStatus::Loading
            ),
            ResourceDrawerTarget::ServiceAccount { .. } => matches!(
                self.resources.list_views.service_accounts.status,
                ServiceAccountsLoadStatus::Idle | ServiceAccountsLoadStatus::Loading
            ),
            ResourceDrawerTarget::Role { .. } => matches!(
                self.resources.list_views.roles.status,
                RolesLoadStatus::Idle | RolesLoadStatus::Loading
            ),
            ResourceDrawerTarget::RoleBinding { .. } => matches!(
                self.resources.list_views.role_bindings.status,
                RoleBindingsLoadStatus::Idle | RoleBindingsLoadStatus::Loading
            ),
            ResourceDrawerTarget::ClusterRole { .. } => matches!(
                self.resources.list_views.cluster_roles.status,
                ClusterRolesLoadStatus::Idle | ClusterRolesLoadStatus::Loading
            ),
            ResourceDrawerTarget::ClusterRoleBinding { .. } => matches!(
                self.resources.list_views.cluster_role_bindings.status,
                ClusterRoleBindingsLoadStatus::Idle | ClusterRoleBindingsLoadStatus::Loading
            ),
            _ => false,
        }
    }

    fn ensure_target_kind_loaded(
        &mut self,
        target: &ResourceDrawerTarget,
        cluster_id: &str,
    ) -> Option<crate::state::ClusterBridgeCommand> {
        use crate::state::{
            ClusterRoleBindingsLoadStatus, ClusterRolesLoadStatus, ConfigMapsLoadStatus,
            CronJobsLoadStatus, DaemonSetsLoadStatus, DeploymentsLoadStatus, IngressesLoadStatus,
            JobsLoadStatus, PersistentVolumeClaimsLoadStatus, PodsLoadStatus,
            ReplicaSetsLoadStatus, RoleBindingsLoadStatus, RolesLoadStatus, SecretsLoadStatus,
            ServiceAccountsLoadStatus, ServicesLoadStatus, StatefulSetsLoadStatus,
        };
        match target {
            ResourceDrawerTarget::Pod { .. }
                if self.resources.pods.status == PodsLoadStatus::Idle =>
            {
                Some(self.resources.pods.begin_load_for_cluster(cluster_id))
            }
            ResourceDrawerTarget::Deployment { .. }
                if self.resources.deployments.status == DeploymentsLoadStatus::Idle =>
            {
                Some(
                    self.resources
                        .deployments
                        .begin_load_for_cluster(cluster_id),
                )
            }
            ResourceDrawerTarget::ReplicaSet { .. }
                if self.resources.replicasets.status == ReplicaSetsLoadStatus::Idle =>
            {
                Some(
                    self.resources
                        .replicasets
                        .begin_load_for_cluster(cluster_id),
                )
            }
            ResourceDrawerTarget::StatefulSet { .. }
                if self.resources.statefulsets.status == StatefulSetsLoadStatus::Idle =>
            {
                Some(
                    self.resources
                        .statefulsets
                        .begin_load_for_cluster(cluster_id),
                )
            }
            ResourceDrawerTarget::DaemonSet { .. }
                if self.resources.daemonsets.status == DaemonSetsLoadStatus::Idle =>
            {
                Some(
                    self.resources
                        .daemonsets
                        .begin_load_for_cluster(cluster_id),
                )
            }
            ResourceDrawerTarget::Job { .. }
                if self.resources.jobs.status == JobsLoadStatus::Idle =>
            {
                Some(self.resources.jobs.begin_load_for_cluster(cluster_id))
            }
            ResourceDrawerTarget::CronJob { .. }
                if self.resources.cronjobs.status == CronJobsLoadStatus::Idle =>
            {
                Some(self.resources.cronjobs.begin_load_for_cluster(cluster_id))
            }
            ResourceDrawerTarget::Service { .. }
                if self.resources.services.status == ServicesLoadStatus::Idle =>
            {
                Some(self.resources.services.begin_load_for_cluster(cluster_id))
            }
            ResourceDrawerTarget::Ingress { .. }
                if self.resources.ingresses.status == IngressesLoadStatus::Idle =>
            {
                Some(self.resources.ingresses.begin_load_for_cluster(cluster_id))
            }
            ResourceDrawerTarget::ConfigMap { .. }
                if self.resources.configmaps.status == ConfigMapsLoadStatus::Idle =>
            {
                Some(
                    self.resources
                        .configmaps
                        .begin_load_for_cluster(cluster_id),
                )
            }
            ResourceDrawerTarget::Secret { .. }
                if self.resources.secrets.status == SecretsLoadStatus::Idle =>
            {
                Some(self.resources.secrets.begin_load_for_cluster(cluster_id))
            }
            ResourceDrawerTarget::PersistentVolumeClaim { .. }
                if self.resources.persistent_volume_claims.status
                    == PersistentVolumeClaimsLoadStatus::Idle =>
            {
                Some(
                    self.resources
                        .persistent_volume_claims
                        .begin_load_for_cluster(cluster_id),
                )
            }
            ResourceDrawerTarget::ServiceAccount { .. }
                if self.resources.list_views.service_accounts.status
                    == ServiceAccountsLoadStatus::Idle =>
            {
                Some(
                    self.resources
                        .list_views
                        .service_accounts
                        .begin_load_for_cluster(cluster_id),
                )
            }
            ResourceDrawerTarget::Role { .. }
                if self.resources.list_views.roles.status == RolesLoadStatus::Idle =>
            {
                Some(
                    self.resources
                        .list_views
                        .roles
                        .begin_load_for_cluster(cluster_id),
                )
            }
            ResourceDrawerTarget::RoleBinding { .. }
                if self.resources.list_views.role_bindings.status
                    == RoleBindingsLoadStatus::Idle =>
            {
                Some(
                    self.resources
                        .list_views
                        .role_bindings
                        .begin_load_for_cluster(cluster_id),
                )
            }
            ResourceDrawerTarget::ClusterRole { .. }
                if self.resources.list_views.cluster_roles.status
                    == ClusterRolesLoadStatus::Idle =>
            {
                Some(
                    self.resources
                        .list_views
                        .cluster_roles
                        .begin_load_for_cluster(cluster_id),
                )
            }
            ResourceDrawerTarget::ClusterRoleBinding { .. }
                if self.resources.list_views.cluster_role_bindings.status
                    == ClusterRoleBindingsLoadStatus::Idle =>
            {
                Some(
                    self.resources
                        .list_views
                        .cluster_role_bindings
                        .begin_load_for_cluster(cluster_id),
                )
            }
            _ => None,
        }
    }

    fn render_drawer_context_header(
        &self,
        target: &ResourceDrawerTarget,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.drawer.active_tab != ResourceDrawerTabId::Overview
            || !target.supports_resource_context()
        {
            return None;
        }
        let snapshot = self.drawer.context_snapshot.as_ref().filter(|s| {
            target
                .context_query_scope()
                .is_some_and(|(tk, tns, tname)| s.kind == tk && s.namespace == tns && s.name == tname)
        });

        let mut diagnostics_el: Option<AnyElement> = None;
        if let ResourceDrawerTarget::Pod { name, namespace } = target
            && let Some(diag) = snapshot.and_then(|s| s.diagnostics.as_ref())
        {
            let prev_entity = cx.entity().clone();
            let pod_ns = namespace.clone();
            let pod_name = name.clone();
            let events_entity = cx.entity().clone();
            let refresh_entity = cx.entity().clone();
            diagnostics_el = render_pod_diagnostics_card(
                diag,
                PodDiagnosticsCardCallbacks {
                    on_open_previous_logs: std::rc::Rc::new(move |container, _w, cx| {
                        let ns = pod_ns.clone();
                        let pod = pod_name.clone();
                        prev_entity.update(cx, |shell, cx| {
                            shell.open_pod_previous_logs(&ns, &pod, Some(container), cx);
                        });
                    }),
                    on_open_events_tab: std::rc::Rc::new(move |_w, cx| {
                        events_entity.update(cx, |shell, cx| {
                            shell.select_drawer_tab(ResourceDrawerTabId::Events, cx);
                        });
                    }),
                    on_refresh: std::rc::Rc::new(move |_w, cx| {
                        refresh_entity.update(cx, |shell, cx| {
                            shell.retry_drawer_context(cx);
                        });
                    }),
                },
                theme,
            );
        }

        let nav_entity = cx.entity().clone();
        let retry_entity = cx.entity().clone();
        let rels_el = render_relationships_section(
            self.drawer.context_status,
            snapshot,
            self.drawer.context_error.as_deref(),
            std::rc::Rc::new(move |next_target, _w, cx| {
                nav_entity.update(cx, |shell, cx| {
                    shell.navigate_drawer_to_related_target(next_target, cx);
                });
            }),
            std::rc::Rc::new(move |_w, cx| {
                retry_entity.update(cx, |shell, cx| {
                    shell.retry_drawer_context(cx);
                });
            }),
            theme,
        );

        Some(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap_4()
                .when_some(diagnostics_el, |el, card| el.child(card))
                .child(rels_el)
                .into_any_element(),
        )
    }

    fn select_drawer_tab(&mut self, tab: ResourceDrawerTabId, cx: &mut Context<Self>) {
        let cluster_id = self.active_cluster_id().map(str::to_string);
        if let Some(cmd) = self.drawer.select_tab(cluster_id.as_deref(), tab) {
            self.dispatch_command(cmd);
        }
        cx.notify();
    }

    fn retry_drawer_yaml(&mut self, cx: &mut Context<Self>) {
        let cluster_id = self.active_cluster_id().map(str::to_string);
        if let Some(cmd) = self.drawer.retry_yaml(cluster_id.as_deref()) {
            self.dispatch_command(cmd);
        }
        cx.notify();
    }

    fn retry_drawer_events(&mut self, cx: &mut Context<Self>) {
        let cluster_id = self.active_cluster_id().map(str::to_string);
        if let Some(cmd) = self.drawer.retry_events(cluster_id.as_deref()) {
            self.dispatch_command(cmd);
        }
        cx.notify();
    }

    fn events_tab_badge(&self, count: usize) -> Option<SharedString> {
        (self.drawer.events_status == DrawerEventsLoadStatus::Loaded)
            .then(|| SharedString::from(count.to_string()))
    }

    fn drawer_events_refresh_callback(&self, cx: &mut Context<Self>) -> views::DrawerVoidCallback {
        let entity = cx.entity().downgrade();
        std::rc::Rc::new(move |_window, cx| {
            let _ = entity.update(cx, |shell, cx| {
                shell.retry_drawer_events(cx);
            });
        })
    }

    pub(crate) fn dismiss_resource_drawer(&mut self, cx: &mut Context<Self>) {
        if self.drawer.is_open {
            self.drawer.close();
            cx.notify();
        }
    }

    fn find_event_for_target(
        &self,
        uid: &str,
        reason: &str,
        namespace: &str,
    ) -> Option<&orbit_core::kubernetes::models::EventInfo> {
        self.resources.events.events.iter().find(|ev| {
            if !uid.is_empty() && !ev.uid.is_empty() {
                ev.uid == uid
            } else {
                ev.namespace == namespace && ev.reason == reason
            }
        })
    }

    pub(crate) fn reconcile_drawer_target_exists(&mut self) {
        let Some(target) = self.drawer.target.as_ref() else {
            return;
        };
        if !self.drawer.is_open {
            return;
        }
        if self.drawer.navigated_via_relationship || self.is_target_kind_idle_or_loading(target) {
            return;
        }
        let exists = match target {
            ResourceDrawerTarget::Deployment { name, namespace } => self
                .resources
                .deployments
                .deployments
                .iter()
                .any(|d| d.name == *name && d.namespace == *namespace),
            ResourceDrawerTarget::StatefulSet { name, namespace } => self
                .resources
                .statefulsets
                .statefulsets
                .iter()
                .any(|s| s.name == *name && s.namespace == *namespace),
            ResourceDrawerTarget::DaemonSet { name, namespace } => self
                .resources
                .daemonsets
                .daemonsets
                .iter()
                .any(|d| d.name == *name && d.namespace == *namespace),
            ResourceDrawerTarget::ReplicaSet { name, namespace } => self
                .resources
                .replicasets
                .replicasets
                .iter()
                .any(|r| r.name == *name && r.namespace == *namespace),
            ResourceDrawerTarget::Job { name, namespace } => self
                .resources
                .jobs
                .jobs
                .iter()
                .any(|j| j.name == *name && j.namespace == *namespace),
            ResourceDrawerTarget::CronJob { name, namespace } => self
                .resources
                .cronjobs
                .cronjobs
                .iter()
                .any(|cj| cj.name == *name && cj.namespace == *namespace),
            ResourceDrawerTarget::PersistentVolume { name } => self
                .resources
                .persistent_volumes
                .persistent_volumes
                .iter()
                .any(|pv| pv.name == *name),
            ResourceDrawerTarget::Node { name } => {
                self.resources.nodes.nodes.iter().any(|n| n.name == *name)
            }
            ResourceDrawerTarget::Namespace { name } => self
                .resources
                .namespaces
                .namespaces
                .iter()
                .any(|ns| ns.name == *name),
            ResourceDrawerTarget::Event {
                uid,
                reason,
                namespace,
                ..
            } => self.find_event_for_target(uid, reason, namespace).is_some(),
            ResourceDrawerTarget::Pod { name, namespace } => self
                .resources
                .pods
                .pods
                .iter()
                .any(|p| p.name == *name && p.namespace == *namespace),
            ResourceDrawerTarget::Service { name, namespace } => self
                .resources
                .services
                .services
                .iter()
                .any(|s| s.name == *name && s.namespace == *namespace),
            ResourceDrawerTarget::Ingress { name, namespace } => self
                .resources
                .ingresses
                .ingresses
                .iter()
                .any(|ing| ing.name == *name && ing.namespace == *namespace),
            ResourceDrawerTarget::ConfigMap { name, namespace } => self
                .resources
                .configmaps
                .configmaps
                .iter()
                .any(|c| c.name == *name && c.namespace == *namespace),
            ResourceDrawerTarget::Secret { name, namespace } => self
                .resources
                .secrets
                .secrets
                .iter()
                .any(|s| s.name == *name && s.namespace == *namespace),
            ResourceDrawerTarget::PersistentVolumeClaim { name, namespace } => self
                .resources
                .persistent_volume_claims
                .persistent_volume_claims
                .iter()
                .any(|p| p.name == *name && p.namespace == *namespace),
            ResourceDrawerTarget::NetworkPolicy { name, namespace } => self
                .resources
                .network_policies
                .network_policies
                .iter()
                .any(|p| p.name == *name && p.namespace == *namespace),
            ResourceDrawerTarget::PodSecurity { name, namespace } => self
                .resources
                .pod_security
                .policies
                .iter()
                .any(|p| p.name == *name && p.namespace == *namespace),
            ResourceDrawerTarget::ResourceQuota { name, namespace } => {
                self.resources.resource_quotas.policies.iter().any(|p| {
                    p.kind.eq_ignore_ascii_case("ResourceQuota")
                        && p.name == *name
                        && p.namespace == *namespace
                })
            }
            ResourceDrawerTarget::LimitRange { name, namespace } => {
                self.resources.resource_quotas.policies.iter().any(|p| {
                    p.kind.eq_ignore_ascii_case("LimitRange")
                        && p.name == *name
                        && p.namespace == *namespace
                })
            }
            ResourceDrawerTarget::Hpa { name, namespace } => self
                .resources
                .list_views
                .hpas
                .hpas
                .iter()
                .any(|h| h.name == *name && h.namespace == *namespace),
            ResourceDrawerTarget::StorageClass { name } => self
                .resources
                .list_views
                .storage_classes
                .classes
                .iter()
                .any(|sc| sc.name == *name),
            ResourceDrawerTarget::ServiceAccount { name, namespace } => self
                .resources
                .list_views
                .service_accounts
                .service_accounts
                .iter()
                .any(|sa| sa.name == *name && sa.namespace == *namespace),
            ResourceDrawerTarget::Role { name, namespace } => self
                .resources
                .list_views
                .roles
                .roles
                .iter()
                .any(|r| r.name == *name && r.namespace == *namespace),
            ResourceDrawerTarget::RoleBinding { name, namespace } => self
                .resources
                .list_views
                .role_bindings
                .role_bindings
                .iter()
                .any(|rb| rb.name == *name && rb.namespace == *namespace),
            ResourceDrawerTarget::ClusterRole { name } => self
                .resources
                .list_views
                .cluster_roles
                .cluster_roles
                .iter()
                .any(|cr| cr.name == *name),
            ResourceDrawerTarget::ClusterRoleBinding { name } => self
                .resources
                .list_views
                .cluster_role_bindings
                .cluster_role_bindings
                .iter()
                .any(|crb| crb.name == *name),
            ResourceDrawerTarget::CustomResourceDefinition { name } => {
                self.resources.crds.find_by_name(name).is_some()
            }
            ResourceDrawerTarget::HelmRelease { name, namespace } => {
                matches!(
                    self.resources.helm_releases.status,
                    crate::state::HelmReleasesLoadStatus::Idle
                        | crate::state::HelmReleasesLoadStatus::Loading
                ) || self
                    .resources
                    .helm_releases
                    .releases
                    .iter()
                    .any(|rel| rel.name == *name && rel.namespace == *namespace)
            }
            ResourceDrawerTarget::CustomResource {
                name, namespace, ..
            } => self
                .resources
                .dynamic_resources
                .items
                .iter()
                .any(|item| item.name == *name && item.namespace == *namespace),
            ResourceDrawerTarget::AdmissionWebhook { is_mutating, name } => {
                let target_kind = if *is_mutating {
                    "MutatingWebhookConfiguration"
                } else {
                    "ValidatingWebhookConfiguration"
                };
                self.resources
                    .list_views
                    .admission_webhooks
                    .policies
                    .iter()
                    .any(|p| p.kind.eq_ignore_ascii_case(target_kind) && p.name == *name)
            }
            ResourceDrawerTarget::SecurityPolicy {
                kind,
                name,
                namespace,
            } => self
                .resources
                .list_views
                .security_overview
                .policies
                .iter()
                .any(|p| {
                    p.kind.eq_ignore_ascii_case(kind)
                        && p.name == *name
                        && p.namespace == *namespace
                }),
        };
        if !exists {
            self.drawer.close();
        }
    }

    fn sync_yaml_viewer_editor_text(
        &mut self,
        yaml: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(editor) = &self.yaml_viewer_editor {
            if self.yaml_viewer_synced_text.as_deref() != Some(yaml) {
                let yaml_owned = yaml.to_string();
                editor.update(cx, |state, cx| {
                    state.set_value(yaml_owned, window, cx);
                });
                self.yaml_viewer_synced_text = Some(yaml.to_string());
            }
        } else {
            let editor = crate::components::new_yaml_viewer_editor(yaml, window, cx);
            self.yaml_viewer_editor = Some(editor);
            self.yaml_viewer_synced_text = Some(yaml.to_string());
        }
    }

    fn render_live_yaml_tab(
        &self,
        subtitle: impl Into<SharedString>,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let copy_entity = cx.entity().clone();
        let on_copied = std::rc::Rc::new(
            move |_copied: SharedString, _w: &mut Window, cx: &mut App| {
                copy_entity.update(cx, |shell, cx| {
                    shell.notify_copied("Copied YAML", "Copied YAML manifest to clipboard", cx);
                });
            },
        );
        let retry_entity = cx.entity().clone();
        let on_retry = std::rc::Rc::new(move |_w: &mut Window, cx: &mut App| {
            retry_entity.update(cx, |shell, cx| {
                shell.retry_drawer_yaml(cx);
            });
        });
        render_yaml_viewer(
            YamlViewerProps {
                status: self.drawer.yaml_status,
                yaml_content: self.drawer.yaml_content.as_deref(),
                editor_state: self.yaml_viewer_editor.as_ref(),
                error_message: self.drawer.yaml_error.as_deref(),
                subtitle: subtitle.into(),
                on_copied: Some(on_copied),
                on_retry: Some(on_retry),
            },
            theme,
        )
    }

    fn build_drawer_target_content(
        &self,
        target: &ResourceDrawerTarget,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> Option<DrawerTargetContent> {
        match target {
            ResourceDrawerTarget::Deployment { .. }
            | ResourceDrawerTarget::StatefulSet { .. }
            | ResourceDrawerTarget::ReplicaSet { .. }
            | ResourceDrawerTarget::DaemonSet { .. }
            | ResourceDrawerTarget::Job { .. }
            | ResourceDrawerTarget::CronJob { .. }
            | ResourceDrawerTarget::Pod { .. }
            | ResourceDrawerTarget::Hpa { .. } => {
                self.build_workload_drawer_content(target, theme, cx)
            }
            ResourceDrawerTarget::Ingress { .. }
            | ResourceDrawerTarget::Service { .. }
            | ResourceDrawerTarget::NetworkPolicy { .. } => {
                self.build_network_drawer_content(target, theme, cx)
            }
            ResourceDrawerTarget::ConfigMap { .. }
            | ResourceDrawerTarget::Secret { .. }
            | ResourceDrawerTarget::PersistentVolume { .. }
            | ResourceDrawerTarget::PersistentVolumeClaim { .. }
            | ResourceDrawerTarget::StorageClass { .. } => {
                self.build_config_storage_drawer_content(target, theme, cx)
            }
            ResourceDrawerTarget::ServiceAccount { .. }
            | ResourceDrawerTarget::Role { .. }
            | ResourceDrawerTarget::RoleBinding { .. }
            | ResourceDrawerTarget::ClusterRole { .. }
            | ResourceDrawerTarget::ClusterRoleBinding { .. } => {
                self.build_rbac_drawer_content(target, theme, cx)
            }
            ResourceDrawerTarget::CustomResourceDefinition { name } => {
                let crd = self.resources.crds.find_by_name(name)?;
                let tabs = vec![
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Overview,
                        label: SharedString::from("Details"),
                        badge: None,
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Yaml,
                        label: SharedString::from("YAML"),
                        badge: None,
                    },
                ];
                let body = match self.drawer.active_tab {
                    ResourceDrawerTabId::Yaml => {
                        self.render_live_yaml_tab(crd.name.clone(), theme, cx)
                    }
                    _ => crate::views::crds::render_crd_drawer_overview(crd, theme),
                };
                Some((
                    SharedString::from(crd.name.clone()),
                    SharedString::from("CustomResourceDefinition"),
                    None,
                    Some(SharedString::from(crd.age.clone())),
                    Some(SharedString::from(crd.scope.as_str())),
                    tabs,
                    body,
                ))
            }
            ResourceDrawerTarget::HelmRelease { name, namespace } => {
                let summary = self
                    .resources
                    .helm_releases
                    .releases
                    .iter()
                    .find(|rel| rel.name == *name && rel.namespace == *namespace);
                let detail = self.drawer.helm_detail.as_ref();
                let status_str = detail
                    .map(|d| d.status.clone())
                    .or_else(|| summary.map(|s| s.status.clone()));
                let age_str = detail
                    .map(|d| d.updated_age.clone())
                    .or_else(|| summary.map(|s| s.updated_age.clone()));
                let history_badge = detail
                    .map(|d| SharedString::from(d.revisions.len().to_string()))
                    .or_else(|| summary.map(|s| SharedString::from(s.total_revisions.to_string())));

                let tabs = vec![
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Overview,
                        label: SharedString::from("Overview"),
                        badge: None,
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Custom(SharedString::from("values")),
                        label: SharedString::from("Values"),
                        badge: None,
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Custom(SharedString::from("manifests")),
                        label: SharedString::from("Manifests"),
                        badge: None,
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Custom(SharedString::from("history")),
                        label: SharedString::from("History"),
                        badge: history_badge,
                    },
                ];

                let entity_retry = cx.entity().downgrade();
                let on_retry: crate::views::ActionCallback = Rc::new(move |_w, cx| {
                    let _ = entity_retry.update(cx, |this, cx| {
                        let cid = this.active_cluster_id().map(str::to_string);
                        if let Some(cmd) = this.drawer.retry_helm_detail(cid.as_deref()) {
                            this.dispatch_command(cmd);
                        }
                        cx.notify();
                    });
                });

                let entity_latest = cx.entity().downgrade();
                let on_return_latest: crate::views::ActionCallback = Rc::new(move |_w, cx| {
                    let _ = entity_latest.update(cx, |this, cx| {
                        let cid = this.active_cluster_id().map(str::to_string);
                        if let Some(cmd) = this.drawer.select_helm_revision(cid.as_deref(), None) {
                            this.dispatch_command(cmd);
                        }
                        cx.notify();
                    });
                });

                let common_props = crate::views::helm_releases::HelmDrawerCommonProps {
                    status: self.drawer.helm_detail_status,
                    detail,
                    error: self.drawer.helm_detail_error.as_deref(),
                    on_retry: on_retry.clone(),
                    on_return_latest,
                };

                let body = match &self.drawer.active_tab {
                    ResourceDrawerTabId::Custom(id) if id.as_ref() == "values" => {
                        let entity_mode = cx.entity().downgrade();
                        let on_mode_change: crate::views::helm_releases::HelmValuesModeCallback =
                            Rc::new(move |mode, _w, cx| {
                                let _ = entity_mode.update(cx, |this, cx| {
                                    this.drawer.set_helm_values_mode(mode);
                                    cx.notify();
                                });
                            });
                        let copy_entity = cx.entity().clone();
                        let on_copied: crate::views::helm_releases::HelmCopiedCallback =
                            Rc::new(move |_copied, _w, cx| {
                                copy_entity.update(cx, |shell, cx| {
                                    shell.notify_copied(
                                        "Copied Values",
                                        "Copied Helm release values to clipboard",
                                        cx,
                                    );
                                });
                            });
                        crate::views::helm_releases::render_helm_drawer_values(
                            common_props,
                            self.drawer.helm_values_mode,
                            self.yaml_viewer_editor.as_ref(),
                            on_mode_change,
                            Some(on_copied),
                            theme,
                        )
                    }
                    ResourceDrawerTabId::Custom(id) if id.as_ref() == "manifests" => {
                        let copy_entity = cx.entity().clone();
                        let on_copied: crate::views::helm_releases::HelmCopiedCallback =
                            Rc::new(move |_copied, _w, cx| {
                                copy_entity.update(cx, |shell, cx| {
                                    shell.notify_copied(
                                        "Copied Manifests",
                                        "Copied Helm rendered manifests to clipboard",
                                        cx,
                                    );
                                });
                            });
                        crate::views::helm_releases::render_helm_drawer_manifests(
                            common_props,
                            self.yaml_viewer_editor.as_ref(),
                            Some(on_copied),
                            theme,
                        )
                    }
                    ResourceDrawerTabId::Custom(id) if id.as_ref() == "history" => {
                        let entity_rev = cx.entity().downgrade();
                        let on_select_rev: crate::views::helm_releases::HelmRevisionSelectCallback =
                            Rc::new(move |rev, _w, cx| {
                                let _ = entity_rev.update(cx, |this, cx| {
                                    let cid = this.active_cluster_id().map(str::to_string);
                                    if let Some(cmd) =
                                        this.drawer.select_helm_revision(cid.as_deref(), Some(rev))
                                    {
                                        this.dispatch_command(cmd);
                                    }
                                    cx.notify();
                                });
                            });
                        crate::views::helm_releases::render_helm_drawer_history(
                            self.drawer.helm_detail_status,
                            detail,
                            self.drawer.helm_detail_error.as_deref(),
                            on_select_rev,
                            on_retry,
                            theme,
                        )
                    }
                    _ => {
                        let copy_entity = cx.entity().clone();
                        let on_copied: crate::views::helm_releases::HelmCopiedCallback =
                            Rc::new(move |_copied, _w, cx| {
                                copy_entity.update(cx, |shell, cx| {
                                    shell.notify_copied(
                                        "Copied Release Notes",
                                        "Copied Helm release notes to clipboard",
                                        cx,
                                    );
                                });
                            });
                        crate::views::helm_releases::render_helm_drawer_overview(
                            common_props,
                            Some(on_copied),
                            theme,
                        )
                    }
                };

                Some((
                    SharedString::from(name.clone()),
                    SharedString::from("HelmRelease"),
                    Some(SharedString::from(namespace.clone())),
                    age_str.map(SharedString::from),
                    status_str.map(SharedString::from),
                    tabs,
                    body,
                ))
            }
            ResourceDrawerTarget::CustomResource {
                spec,
                name,
                namespace,
            } => {
                let item = self
                    .resources
                    .dynamic_resources
                    .items
                    .iter()
                    .find(|i| i.name == *name && i.namespace == *namespace)?;
                let printer_cols = self
                    .resources
                    .crds
                    .find_by_spec(spec)
                    .and_then(|c| c.preferred_version_info())
                    .map(|v| v.printer_columns.as_slice())
                    .unwrap_or(&[]);
                let tabs = vec![
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Overview,
                        label: SharedString::from("Details"),
                        badge: None,
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Yaml,
                        label: SharedString::from("YAML"),
                        badge: None,
                    },
                ];
                let body = match self.drawer.active_tab {
                    ResourceDrawerTabId::Yaml => {
                        self.render_live_yaml_tab(item.name.clone(), theme, cx)
                    }
                    _ => crate::views::custom_resources::render_custom_resource_drawer_overview(
                        spec,
                        item,
                        printer_cols,
                        theme,
                    ),
                };
                Some((
                    SharedString::from(item.name.clone()),
                    SharedString::from(spec.kind.clone()),
                    item.namespace.clone().map(SharedString::from),
                    Some(SharedString::from(item.age.clone())),
                    Some(SharedString::from(spec.api_version())),
                    tabs,
                    body,
                ))
            }
            ResourceDrawerTarget::Node { .. }
            | ResourceDrawerTarget::Namespace { .. }
            | ResourceDrawerTarget::Event { .. }
            | ResourceDrawerTarget::PodSecurity { .. }
            | ResourceDrawerTarget::ResourceQuota { .. }
            | ResourceDrawerTarget::LimitRange { .. }
            | ResourceDrawerTarget::AdmissionWebhook { .. }
            | ResourceDrawerTarget::SecurityPolicy { .. } => {
                self.build_cluster_security_drawer_content(target, theme, cx)
            }
        }
    }

    fn build_workload_drawer_content(
        &self,
        target: &ResourceDrawerTarget,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> Option<DrawerTargetContent> {
        match target {
            ResourceDrawerTarget::Deployment { name, namespace } => {
                let dep = self
                    .resources
                    .deployments
                    .deployments
                    .iter()
                    .find(|d| d.name == *name && d.namespace == *namespace)?;
                let matched_events =
                    views::deployments::filter_events_for_deployment(&self.drawer.events, dep);
                let rollout_badge = self
                    .drawer
                    .rollout_snapshot
                    .as_ref()
                    .filter(|s| {
                        s.kind == "Deployment" && s.namespace == dep.namespace && s.name == dep.name
                    })
                    .map(|s| SharedString::from(s.revisions.len().to_string()));
                let tabs = vec![
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Overview,
                        label: SharedString::from("Overview"),
                        badge: None,
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::RolloutHistory,
                        label: SharedString::from("Rollouts"),
                        badge: rollout_badge,
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Events,
                        label: SharedString::from("Events"),
                        badge: self.events_tab_badge(matched_events.len()),
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Yaml,
                        label: SharedString::from("YAML"),
                        badge: None,
                    },
                ];
                let body = match self.drawer.active_tab {
                    ResourceDrawerTabId::Overview => {
                        views::deployments::render_deployment_drawer_overview(dep, theme)
                    }
                    ResourceDrawerTabId::RolloutHistory => self.render_rollout_history_drawer_tab(
                        "Deployment",
                        &dep.namespace,
                        &dep.name,
                        Some(dep.paused),
                        theme,
                        cx,
                    ),
                    ResourceDrawerTabId::Events => {
                        views::deployments::render_deployment_drawer_events(
                            &self.drawer.events,
                            self.drawer.events_status,
                            self.drawer.events_error.as_deref(),
                            Some(self.drawer_events_refresh_callback(cx)),
                            dep,
                            theme,
                        )
                    }
                    ResourceDrawerTabId::Yaml => self.render_live_yaml_tab(
                        format!("{}/{}", dep.namespace, dep.name),
                        theme,
                        cx,
                    ),
                    ResourceDrawerTabId::Custom(_) => div().into_any_element(),
                };
                let status_label = if dep.paused {
                    "Paused".to_string()
                } else {
                    dep.status.clone()
                };
                Some((
                    SharedString::from(dep.name.clone()),
                    SharedString::from("Deployment"),
                    Some(SharedString::from(dep.namespace.clone())),
                    Some(SharedString::from(dep.age.clone())),
                    Some(SharedString::from(status_label)),
                    tabs,
                    body,
                ))
            }
            ResourceDrawerTarget::StatefulSet { name, namespace } => {
                let ss = self
                    .resources
                    .statefulsets
                    .statefulsets
                    .iter()
                    .find(|s| s.name == *name && s.namespace == *namespace)?;
                let matched_events =
                    views::statefulsets::filter_events_for_statefulset(&self.drawer.events, ss);
                let rollout_badge = self
                    .drawer
                    .rollout_snapshot
                    .as_ref()
                    .filter(|s| {
                        s.kind == "StatefulSet" && s.namespace == ss.namespace && s.name == ss.name
                    })
                    .map(|s| SharedString::from(s.revisions.len().to_string()));
                let tabs = vec![
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Overview,
                        label: SharedString::from("Overview"),
                        badge: None,
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::RolloutHistory,
                        label: SharedString::from("Rollouts"),
                        badge: rollout_badge,
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Events,
                        label: SharedString::from("Events"),
                        badge: self.events_tab_badge(matched_events.len()),
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Yaml,
                        label: SharedString::from("YAML"),
                        badge: None,
                    },
                ];
                let body = match self.drawer.active_tab {
                    ResourceDrawerTabId::Overview => {
                        views::statefulsets::render_statefulset_drawer_overview(ss, theme)
                    }
                    ResourceDrawerTabId::RolloutHistory => self.render_rollout_history_drawer_tab(
                        "StatefulSet",
                        &ss.namespace,
                        &ss.name,
                        None,
                        theme,
                        cx,
                    ),
                    ResourceDrawerTabId::Events => {
                        views::statefulsets::render_statefulset_drawer_events(
                            &self.drawer.events,
                            self.drawer.events_status,
                            self.drawer.events_error.as_deref(),
                            Some(self.drawer_events_refresh_callback(cx)),
                            ss,
                            theme,
                        )
                    }
                    ResourceDrawerTabId::Yaml => self.render_live_yaml_tab(
                        format!("{}/{}", ss.namespace, ss.name),
                        theme,
                        cx,
                    ),
                    ResourceDrawerTabId::Custom(_) => div().into_any_element(),
                };
                Some((
                    SharedString::from(ss.name.clone()),
                    SharedString::from("StatefulSet"),
                    Some(SharedString::from(ss.namespace.clone())),
                    Some(SharedString::from(ss.age.clone())),
                    Some(SharedString::from(ss.status.clone())),
                    tabs,
                    body,
                ))
            }
            ResourceDrawerTarget::ReplicaSet { name, namespace } => {
                let rs = self
                    .resources
                    .replicasets
                    .replicasets
                    .iter()
                    .find(|r| r.name == *name && r.namespace == *namespace)?;
                let matched_events =
                    views::replicasets::filter_events_for_replicaset(&self.drawer.events, rs);
                let tabs = vec![
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Overview,
                        label: SharedString::from("Overview"),
                        badge: None,
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Events,
                        label: SharedString::from("Events"),
                        badge: self.events_tab_badge(matched_events.len()),
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Yaml,
                        label: SharedString::from("YAML"),
                        badge: None,
                    },
                ];
                let body = match self.drawer.active_tab {
                    ResourceDrawerTabId::Overview => {
                        views::replicasets::render_replicaset_drawer_overview(rs, theme)
                    }
                    ResourceDrawerTabId::Events => {
                        views::replicasets::render_replicaset_drawer_events(
                            &self.drawer.events,
                            self.drawer.events_status,
                            self.drawer.events_error.as_deref(),
                            Some(self.drawer_events_refresh_callback(cx)),
                            rs,
                            theme,
                        )
                    }
                    ResourceDrawerTabId::Yaml => self.render_live_yaml_tab(
                        format!("{}/{}", rs.namespace, rs.name),
                        theme,
                        cx,
                    ),
                    ResourceDrawerTabId::RolloutHistory | ResourceDrawerTabId::Custom(_) => {
                        div().into_any_element()
                    }
                };
                Some((
                    SharedString::from(rs.name.clone()),
                    SharedString::from("ReplicaSet"),
                    Some(SharedString::from(rs.namespace.clone())),
                    Some(SharedString::from(rs.age.clone())),
                    Some(SharedString::from(rs.status.clone())),
                    tabs,
                    body,
                ))
            }
            ResourceDrawerTarget::DaemonSet { name, namespace } => {
                let ds = self
                    .resources
                    .daemonsets
                    .daemonsets
                    .iter()
                    .find(|d| d.name == *name && d.namespace == *namespace)?;
                let matched_events =
                    views::daemonsets::filter_events_for_daemonset(&self.drawer.events, ds);
                let rollout_badge = self
                    .drawer
                    .rollout_snapshot
                    .as_ref()
                    .filter(|s| {
                        s.kind == "DaemonSet" && s.namespace == ds.namespace && s.name == ds.name
                    })
                    .map(|s| SharedString::from(s.revisions.len().to_string()));
                let tabs = vec![
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Overview,
                        label: SharedString::from("Overview"),
                        badge: None,
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::RolloutHistory,
                        label: SharedString::from("Rollouts"),
                        badge: rollout_badge,
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Events,
                        label: SharedString::from("Events"),
                        badge: self.events_tab_badge(matched_events.len()),
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Yaml,
                        label: SharedString::from("YAML"),
                        badge: None,
                    },
                ];
                let body = match self.drawer.active_tab {
                    ResourceDrawerTabId::Overview => {
                        views::daemonsets::render_daemonset_drawer_overview(ds, theme)
                    }
                    ResourceDrawerTabId::RolloutHistory => self.render_rollout_history_drawer_tab(
                        "DaemonSet",
                        &ds.namespace,
                        &ds.name,
                        None,
                        theme,
                        cx,
                    ),
                    ResourceDrawerTabId::Events => {
                        views::daemonsets::render_daemonset_drawer_events(
                            &self.drawer.events,
                            self.drawer.events_status,
                            self.drawer.events_error.as_deref(),
                            Some(self.drawer_events_refresh_callback(cx)),
                            ds,
                            theme,
                        )
                    }
                    ResourceDrawerTabId::Yaml => self.render_live_yaml_tab(
                        format!("{}/{}", ds.namespace, ds.name),
                        theme,
                        cx,
                    ),
                    ResourceDrawerTabId::Custom(_) => div().into_any_element(),
                };
                Some((
                    SharedString::from(ds.name.clone()),
                    SharedString::from("DaemonSet"),
                    Some(SharedString::from(ds.namespace.clone())),
                    Some(SharedString::from(ds.age.clone())),
                    Some(SharedString::from(ds.status.clone())),
                    tabs,
                    body,
                ))
            }
            ResourceDrawerTarget::Job { name, namespace } => {
                let job = self
                    .resources
                    .jobs
                    .jobs
                    .iter()
                    .find(|j| j.name == *name && j.namespace == *namespace)?;
                let matched_events = views::jobs::filter_events_for_job(&self.drawer.events, job);
                let tabs = vec![
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Overview,
                        label: SharedString::from("Overview"),
                        badge: None,
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Events,
                        label: SharedString::from("Events"),
                        badge: self.events_tab_badge(matched_events.len()),
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Yaml,
                        label: SharedString::from("YAML"),
                        badge: None,
                    },
                ];
                let body = match self.drawer.active_tab {
                    ResourceDrawerTabId::Overview => {
                        views::jobs::render_job_drawer_overview(job, theme)
                    }
                    ResourceDrawerTabId::Events => views::jobs::render_job_drawer_events(
                        &self.drawer.events,
                        self.drawer.events_status,
                        self.drawer.events_error.as_deref(),
                        Some(self.drawer_events_refresh_callback(cx)),
                        job,
                        theme,
                    ),
                    ResourceDrawerTabId::Yaml => self.render_live_yaml_tab(
                        format!("{}/{}", job.namespace, job.name),
                        theme,
                        cx,
                    ),
                    ResourceDrawerTabId::RolloutHistory | ResourceDrawerTabId::Custom(_) => {
                        div().into_any_element()
                    }
                };
                Some((
                    SharedString::from(job.name.clone()),
                    SharedString::from("Job"),
                    Some(SharedString::from(job.namespace.clone())),
                    Some(SharedString::from(job.age.clone())),
                    Some(SharedString::from(job.status.clone())),
                    tabs,
                    body,
                ))
            }
            ResourceDrawerTarget::CronJob { name, namespace } => {
                let cj = self
                    .resources
                    .cronjobs
                    .cronjobs
                    .iter()
                    .find(|c| c.name == *name && c.namespace == *namespace)?;
                let matched_events =
                    views::cronjobs::filter_events_for_cronjob(&self.drawer.events, cj);
                let tabs = vec![
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Overview,
                        label: SharedString::from("Overview"),
                        badge: None,
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Events,
                        label: SharedString::from("Events"),
                        badge: self.events_tab_badge(matched_events.len()),
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Yaml,
                        label: SharedString::from("YAML"),
                        badge: None,
                    },
                ];
                let body = match self.drawer.active_tab {
                    ResourceDrawerTabId::Overview => {
                        views::cronjobs::render_cronjob_drawer_overview(cj, theme)
                    }
                    ResourceDrawerTabId::Events => views::cronjobs::render_cronjob_drawer_events(
                        &self.drawer.events,
                        self.drawer.events_status,
                        self.drawer.events_error.as_deref(),
                        Some(self.drawer_events_refresh_callback(cx)),
                        cj,
                        theme,
                    ),
                    ResourceDrawerTabId::Yaml => self.render_live_yaml_tab(
                        format!("{}/{}", cj.namespace, cj.name),
                        theme,
                        cx,
                    ),
                    ResourceDrawerTabId::RolloutHistory | ResourceDrawerTabId::Custom(_) => {
                        div().into_any_element()
                    }
                };
                Some((
                    SharedString::from(cj.name.clone()),
                    SharedString::from("CronJob"),
                    Some(SharedString::from(cj.namespace.clone())),
                    Some(SharedString::from(cj.age.clone())),
                    Some(SharedString::from(views::cronjobs::cronjob_suspend_status(
                        cj.suspend,
                    ))),
                    tabs,
                    body,
                ))
            }
            ResourceDrawerTarget::Pod { name, namespace } => {
                let pod = self
                    .resources
                    .pods
                    .pods
                    .iter()
                    .find(|p| p.name == *name && p.namespace == *namespace)?;
                let matched_events = views::pods::filter_events_for_pod(&self.drawer.events, pod);
                let tabs = vec![
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Overview,
                        label: SharedString::from("Overview"),
                        badge: None,
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Events,
                        label: SharedString::from("Events"),
                        badge: self.events_tab_badge(matched_events.len()),
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Yaml,
                        label: SharedString::from("YAML"),
                        badge: None,
                    },
                ];
                let body = match self.drawer.active_tab {
                    ResourceDrawerTabId::Overview => {
                        views::pods::render_pod_drawer_overview(pod, theme)
                    }
                    ResourceDrawerTabId::Events => views::pods::render_pod_drawer_events(
                        &self.drawer.events,
                        self.drawer.events_status,
                        self.drawer.events_error.as_deref(),
                        Some(self.drawer_events_refresh_callback(cx)),
                        pod,
                        theme,
                    ),
                    ResourceDrawerTabId::Yaml => self.render_live_yaml_tab(
                        format!("{}/{}", pod.namespace, pod.name),
                        theme,
                        cx,
                    ),
                    ResourceDrawerTabId::RolloutHistory | ResourceDrawerTabId::Custom(_) => {
                        div().into_any_element()
                    }
                };
                Some((
                    SharedString::from(pod.name.clone()),
                    SharedString::from("Pod"),
                    Some(SharedString::from(pod.namespace.clone())),
                    Some(SharedString::from(pod.age.clone())),
                    Some(SharedString::from(pod.status.clone())),
                    tabs,
                    body,
                ))
            }
            ResourceDrawerTarget::Hpa { name, namespace } => {
                let hpa = self
                    .resources
                    .list_views
                    .hpas
                    .hpas
                    .iter()
                    .find(|h| h.name == *name && h.namespace == *namespace)?;
                let matched_events = views::hpas::filter_events_for_hpa(&self.drawer.events, hpa);
                let tabs = vec![
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Overview,
                        label: SharedString::from("Overview"),
                        badge: None,
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Events,
                        label: SharedString::from("Events"),
                        badge: self.events_tab_badge(matched_events.len()),
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Yaml,
                        label: SharedString::from("YAML"),
                        badge: None,
                    },
                ];
                let body = match self.drawer.active_tab {
                    ResourceDrawerTabId::Overview => {
                        views::hpas::render_hpa_drawer_overview(hpa, theme)
                    }
                    ResourceDrawerTabId::Events => views::hpas::render_hpa_drawer_events(
                        &matched_events,
                        self.drawer.events_status,
                        self.drawer.events_error.as_deref(),
                        Some(self.drawer_events_refresh_callback(cx)),
                        theme,
                    ),
                    ResourceDrawerTabId::Yaml => self.render_live_yaml_tab(
                        format!("{}/{}", hpa.namespace, hpa.name),
                        theme,
                        cx,
                    ),
                    ResourceDrawerTabId::RolloutHistory | ResourceDrawerTabId::Custom(_) => {
                        div().into_any_element()
                    }
                };
                Some((
                    SharedString::from(hpa.name.clone()),
                    SharedString::from("HorizontalPodAutoscaler"),
                    Some(SharedString::from(hpa.namespace.clone())),
                    Some(SharedString::from(hpa.age.clone())),
                    Some(SharedString::from(hpa.status.clone())),
                    tabs,
                    body,
                ))
            }
            _ => None,
        }
    }

    fn build_network_drawer_content(
        &self,
        target: &ResourceDrawerTarget,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> Option<DrawerTargetContent> {
        match target {
            ResourceDrawerTarget::Ingress { name, namespace } => {
                let ing = self
                    .resources
                    .ingresses
                    .ingresses
                    .iter()
                    .find(|i| i.name == *name && i.namespace == *namespace)?;
                let matched_events =
                    views::ingresses::filter_events_for_ingress(&self.drawer.events, ing);
                let rules_tab_id = ResourceDrawerTabId::Custom(SharedString::from("rules"));
                let tabs = vec![
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Overview,
                        label: SharedString::from("Overview"),
                        badge: None,
                    },
                    ResourceDrawerTabDef {
                        id: rules_tab_id.clone(),
                        label: SharedString::from("Rules"),
                        badge: Some(SharedString::from(ing.rules_summary.len().to_string())),
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Events,
                        label: SharedString::from("Events"),
                        badge: self.events_tab_badge(matched_events.len()),
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Yaml,
                        label: SharedString::from("YAML"),
                        badge: None,
                    },
                ];
                let body = match &self.drawer.active_tab {
                    ResourceDrawerTabId::Overview => {
                        views::ingresses::render_ingress_drawer_overview(ing, theme)
                    }
                    ResourceDrawerTabId::Custom(id) if id.as_ref() == "rules" => {
                        views::ingresses::render_ingress_drawer_rules(ing, theme)
                    }
                    ResourceDrawerTabId::Events => views::ingresses::render_ingress_drawer_events(
                        &self.drawer.events,
                        self.drawer.events_status,
                        self.drawer.events_error.as_deref(),
                        Some(self.drawer_events_refresh_callback(cx)),
                        ing,
                        theme,
                    ),
                    ResourceDrawerTabId::Yaml => self.render_live_yaml_tab(
                        format!("{}/{}", ing.namespace, ing.name),
                        theme,
                        cx,
                    ),
                    ResourceDrawerTabId::RolloutHistory | ResourceDrawerTabId::Custom(_) => {
                        div().into_any_element()
                    }
                };
                Some((
                    SharedString::from(ing.name.clone()),
                    SharedString::from("Ingress"),
                    Some(SharedString::from(ing.namespace.clone())),
                    Some(SharedString::from(ing.age.clone())),
                    ing.class_name
                        .as_deref()
                        .filter(|c| !c.trim().is_empty())
                        .map(|c| SharedString::from(c.to_string())),
                    tabs,
                    body,
                ))
            }
            ResourceDrawerTarget::Service { name, namespace } => {
                let svc = self
                    .resources
                    .services
                    .services
                    .iter()
                    .find(|s| s.name == *name && s.namespace == *namespace)?;
                let matched_events =
                    views::services::filter_events_for_service(&self.drawer.events, svc);
                let tabs = vec![
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Overview,
                        label: SharedString::from("Overview"),
                        badge: None,
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Events,
                        label: SharedString::from("Events"),
                        badge: self.events_tab_badge(matched_events.len()),
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Yaml,
                        label: SharedString::from("YAML"),
                        badge: None,
                    },
                ];
                let body = match self.drawer.active_tab {
                    ResourceDrawerTabId::Overview => {
                        views::services::render_service_drawer_overview(svc, theme)
                    }
                    ResourceDrawerTabId::Events => views::services::render_service_drawer_events(
                        &self.drawer.events,
                        self.drawer.events_status,
                        self.drawer.events_error.as_deref(),
                        Some(self.drawer_events_refresh_callback(cx)),
                        svc,
                        theme,
                    ),
                    ResourceDrawerTabId::Yaml => self.render_live_yaml_tab(
                        format!("{}/{}", svc.namespace, svc.name),
                        theme,
                        cx,
                    ),
                    ResourceDrawerTabId::RolloutHistory | ResourceDrawerTabId::Custom(_) => {
                        div().into_any_element()
                    }
                };
                Some((
                    SharedString::from(svc.name.clone()),
                    SharedString::from("Service"),
                    Some(SharedString::from(svc.namespace.clone())),
                    Some(SharedString::from(svc.age.clone())),
                    Some(SharedString::from(svc.r#type.clone())),
                    tabs,
                    body,
                ))
            }
            ResourceDrawerTarget::NetworkPolicy { name, namespace } => {
                let policy = self
                    .resources
                    .network_policies
                    .network_policies
                    .iter()
                    .find(|p| p.name == *name && p.namespace == *namespace)?;
                let matched_events = views::network_policies::filter_events_for_network_policy(
                    &self.drawer.events,
                    policy,
                );
                let tabs = vec![
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Overview,
                        label: SharedString::from("Overview"),
                        badge: None,
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Events,
                        label: SharedString::from("Events"),
                        badge: self.events_tab_badge(matched_events.len()),
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Yaml,
                        label: SharedString::from("YAML"),
                        badge: None,
                    },
                ];
                let body = match self.drawer.active_tab {
                    ResourceDrawerTabId::Overview => {
                        views::network_policies::render_network_policy_drawer_overview(
                            policy, theme,
                        )
                    }
                    ResourceDrawerTabId::Events => {
                        views::network_policies::render_network_policy_drawer_events(
                            &matched_events,
                            self.drawer.events_status,
                            self.drawer.events_error.as_deref(),
                            Some(self.drawer_events_refresh_callback(cx)),
                            theme,
                        )
                    }
                    ResourceDrawerTabId::Yaml => self.render_live_yaml_tab(
                        format!("{}/{}", policy.namespace, policy.name),
                        theme,
                        cx,
                    ),
                    ResourceDrawerTabId::RolloutHistory | ResourceDrawerTabId::Custom(_) => {
                        div().into_any_element()
                    }
                };
                Some((
                    SharedString::from(policy.name.clone()),
                    SharedString::from("NetworkPolicy"),
                    Some(SharedString::from(policy.namespace.clone())),
                    Some(SharedString::from(policy.last_updated.clone())),
                    Some(SharedString::from(policy.status.clone())),
                    tabs,
                    body,
                ))
            }
            _ => None,
        }
    }

    fn build_config_storage_drawer_content(
        &self,
        target: &ResourceDrawerTarget,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> Option<DrawerTargetContent> {
        match target {
            ResourceDrawerTarget::ConfigMap { name, namespace } => {
                let cm = self
                    .resources
                    .configmaps
                    .configmaps
                    .iter()
                    .find(|c| c.name == *name && c.namespace == *namespace)?;
                let matched_events =
                    views::configmaps::filter_events_for_configmap(&self.drawer.events, cm);
                let tabs = vec![
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Overview,
                        label: SharedString::from("Overview"),
                        badge: None,
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Custom(SharedString::from("data")),
                        label: SharedString::from("Data"),
                        badge: Some(SharedString::from(cm.keys_count.to_string())),
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Events,
                        label: SharedString::from("Events"),
                        badge: self.events_tab_badge(matched_events.len()),
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Yaml,
                        label: SharedString::from("YAML"),
                        badge: None,
                    },
                ];
                let body = match &self.drawer.active_tab {
                    ResourceDrawerTabId::Overview => {
                        views::configmaps::render_configmap_drawer_overview(cm, theme)
                    }
                    ResourceDrawerTabId::Custom(id) if id.as_ref() == "data" => {
                        let copy_entity = cx.entity().clone();
                        views::configmaps::render_configmap_drawer_data(
                            cm,
                            theme,
                            move |kind, copied, _window, cx| {
                                copy_entity.update(cx, |shell, cx| {
                                    if kind == "key" {
                                        shell.notify_copied(
                                            "Copied ConfigMap Key",
                                            format!("Copied {copied} to clipboard"),
                                            cx,
                                        );
                                    } else {
                                        shell.notify_copied(
                                            "Copied ConfigMap Value",
                                            "Copied ConfigMap value to clipboard",
                                            cx,
                                        );
                                    }
                                });
                            },
                        )
                    }
                    ResourceDrawerTabId::Events => {
                        views::configmaps::render_configmap_drawer_events(
                            &self.drawer.events,
                            self.drawer.events_status,
                            self.drawer.events_error.as_deref(),
                            Some(self.drawer_events_refresh_callback(cx)),
                            cm,
                            theme,
                        )
                    }
                    ResourceDrawerTabId::Yaml => self.render_live_yaml_tab(
                        format!("{}/{}", cm.namespace, cm.name),
                        theme,
                        cx,
                    ),
                    ResourceDrawerTabId::RolloutHistory | ResourceDrawerTabId::Custom(_) => {
                        div().into_any_element()
                    }
                };
                let status_label = if cm.immutable { "Immutable" } else { "Mutable" };
                Some((
                    SharedString::from(cm.name.clone()),
                    SharedString::from("ConfigMap"),
                    Some(SharedString::from(cm.namespace.clone())),
                    Some(SharedString::from(cm.age.clone())),
                    Some(SharedString::from(status_label)),
                    tabs,
                    body,
                ))
            }
            ResourceDrawerTarget::Secret { name, namespace } => {
                let sec = self
                    .resources
                    .secrets
                    .secrets
                    .iter()
                    .find(|s| s.name == *name && s.namespace == *namespace)?;
                let matched_events =
                    views::secrets::filter_events_for_secret(&self.drawer.events, sec);
                let tabs = vec![
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Overview,
                        label: SharedString::from("Overview"),
                        badge: None,
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Custom(SharedString::from("data")),
                        label: SharedString::from("Data"),
                        badge: Some(SharedString::from(sec.keys_count.to_string())),
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Events,
                        label: SharedString::from("Events"),
                        badge: self.events_tab_badge(matched_events.len()),
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Yaml,
                        label: SharedString::from("YAML"),
                        badge: None,
                    },
                ];
                let reveal_entity = cx.entity().clone();
                let copy_entity = cx.entity().clone();
                let body = match &self.drawer.active_tab {
                    ResourceDrawerTabId::Overview => {
                        views::secrets::render_secret_drawer_overview(sec, theme)
                    }
                    ResourceDrawerTabId::Custom(id) if id.as_ref() == "data" => {
                        views::secrets::render_secret_drawer_data(
                            sec,
                            &self.drawer.revealed_secret_keys,
                            theme,
                            move |key, _window, cx| {
                                reveal_entity.update(cx, |shell, cx| {
                                    shell.drawer.toggle_secret_key_revealed(&key);
                                    cx.notify();
                                });
                            },
                            move |kind, copied, _window, cx| {
                                copy_entity.update(cx, |shell, cx| {
                                    if kind == "key" {
                                        shell.notify_copied(
                                            "Copied Secret Key",
                                            format!("Copied {copied} to clipboard"),
                                            cx,
                                        );
                                    } else {
                                        shell.notify_copied(
                                            "Copied Secret Value",
                                            "Copied secret value to clipboard",
                                            cx,
                                        );
                                    }
                                });
                            },
                        )
                    }
                    ResourceDrawerTabId::Events => views::secrets::render_secret_drawer_events(
                        &self.drawer.events,
                        self.drawer.events_status,
                        self.drawer.events_error.as_deref(),
                        Some(self.drawer_events_refresh_callback(cx)),
                        sec,
                        theme,
                    ),
                    ResourceDrawerTabId::Yaml => self.render_live_yaml_tab(
                        format!("{}/{}", sec.namespace, sec.name),
                        theme,
                        cx,
                    ),
                    ResourceDrawerTabId::RolloutHistory | ResourceDrawerTabId::Custom(_) => {
                        div().into_any_element()
                    }
                };
                let status_label = if sec.immutable {
                    "Immutable"
                } else {
                    "Mutable"
                };
                Some((
                    SharedString::from(sec.name.clone()),
                    SharedString::from("Secret"),
                    Some(SharedString::from(sec.namespace.clone())),
                    Some(SharedString::from(sec.age.clone())),
                    Some(SharedString::from(status_label)),
                    tabs,
                    body,
                ))
            }
            ResourceDrawerTarget::PersistentVolume { name } => {
                let pv = self
                    .resources
                    .persistent_volumes
                    .persistent_volumes
                    .iter()
                    .find(|p| p.name == *name)?;
                let matched_events = views::persistent_volumes::filter_events_for_persistent_volume(
                    &self.drawer.events,
                    pv,
                );
                let tabs = vec![
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Overview,
                        label: SharedString::from("Overview"),
                        badge: None,
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Events,
                        label: SharedString::from("Events"),
                        badge: self.events_tab_badge(matched_events.len()),
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Yaml,
                        label: SharedString::from("YAML"),
                        badge: None,
                    },
                ];
                let body = match self.drawer.active_tab {
                    ResourceDrawerTabId::Overview => {
                        views::persistent_volumes::render_persistent_volume_drawer_overview(
                            pv, theme,
                        )
                    }
                    ResourceDrawerTabId::Events => {
                        views::persistent_volumes::render_persistent_volume_drawer_events(
                            &matched_events,
                            self.drawer.events_status,
                            self.drawer.events_error.as_deref(),
                            Some(self.drawer_events_refresh_callback(cx)),
                            theme,
                        )
                    }
                    ResourceDrawerTabId::Yaml => {
                        self.render_live_yaml_tab(pv.name.clone(), theme, cx)
                    }
                    ResourceDrawerTabId::RolloutHistory | ResourceDrawerTabId::Custom(_) => {
                        div().into_any_element()
                    }
                };
                Some((
                    SharedString::from(pv.name.clone()),
                    SharedString::from("PersistentVolume"),
                    None,
                    Some(SharedString::from(pv.age.clone())),
                    Some(SharedString::from(pv.status.clone())),
                    tabs,
                    body,
                ))
            }
            ResourceDrawerTarget::PersistentVolumeClaim { name, namespace } => {
                let pvc = self
                    .resources
                    .persistent_volume_claims
                    .persistent_volume_claims
                    .iter()
                    .find(|p| p.name == *name && p.namespace == *namespace)?;
                let matched_events =
                    views::persistent_volume_claims::filter_events_for_persistent_volume_claim(
                        &self.drawer.events,
                        pvc,
                    );
                let tabs = vec![
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Overview,
                        label: SharedString::from("Overview"),
                        badge: None,
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Events,
                        label: SharedString::from("Events"),
                        badge: self.events_tab_badge(matched_events.len()),
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Yaml,
                        label: SharedString::from("YAML"),
                        badge: None,
                    },
                ];
                let body = match self.drawer.active_tab {
                    ResourceDrawerTabId::Overview => {
                        views::persistent_volume_claims::render_persistent_volume_claim_drawer_overview(
                            pvc, theme,
                        )
                    }
                    ResourceDrawerTabId::Events => {
                        views::persistent_volume_claims::render_persistent_volume_claim_drawer_events(
                            &matched_events,
                            self.drawer.events_status,
                        self.drawer.events_error.as_deref(),
                        Some(self.drawer_events_refresh_callback(cx)),
                            theme,
                        )
                    }
                    ResourceDrawerTabId::Yaml => self.render_live_yaml_tab(
                        format!("{}/{}", pvc.namespace, pvc.name),
                        theme,
                        cx,
                    ),
                    ResourceDrawerTabId::RolloutHistory | ResourceDrawerTabId::Custom(_) => {
                        div().into_any_element()
                    }
                };
                Some((
                    SharedString::from(pvc.name.clone()),
                    SharedString::from("PersistentVolumeClaim"),
                    Some(SharedString::from(pvc.namespace.clone())),
                    Some(SharedString::from(pvc.age.clone())),
                    Some(SharedString::from(pvc.status.clone())),
                    tabs,
                    body,
                ))
            }
            ResourceDrawerTarget::StorageClass { name } => {
                let sc = self
                    .resources
                    .list_views
                    .storage_classes
                    .classes
                    .iter()
                    .find(|c| c.name == *name)?;
                let matched_events = views::storage_classes::filter_events_for_storage_class(
                    &self.drawer.events,
                    sc,
                );
                let tabs = vec![
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Overview,
                        label: SharedString::from("Overview"),
                        badge: None,
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Events,
                        label: SharedString::from("Events"),
                        badge: self.events_tab_badge(matched_events.len()),
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Yaml,
                        label: SharedString::from("YAML"),
                        badge: None,
                    },
                ];
                let body = match self.drawer.active_tab {
                    ResourceDrawerTabId::Overview => {
                        views::storage_classes::render_storage_class_drawer_overview(sc, theme)
                    }
                    ResourceDrawerTabId::Events => {
                        views::storage_classes::render_storage_class_drawer_events(
                            &matched_events,
                            self.drawer.events_status,
                            self.drawer.events_error.as_deref(),
                            Some(self.drawer_events_refresh_callback(cx)),
                            theme,
                        )
                    }
                    ResourceDrawerTabId::Yaml => {
                        self.render_live_yaml_tab(format!("StorageClass/{}", sc.name), theme, cx)
                    }
                    ResourceDrawerTabId::RolloutHistory | ResourceDrawerTabId::Custom(_) => {
                        div().into_any_element()
                    }
                };
                Some((
                    SharedString::from(sc.name.clone()),
                    SharedString::from("StorageClass"),
                    None,
                    Some(SharedString::from(sc.age.clone())),
                    None,
                    tabs,
                    body,
                ))
            }
            _ => None,
        }
    }

    fn build_rbac_drawer_content(
        &self,
        target: &ResourceDrawerTarget,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> Option<DrawerTargetContent> {
        let on_navigate = {
            let entity = cx.entity().downgrade();
            Rc::new(
                move |next_target: ResourceDrawerTarget, _w: &mut Window, cx: &mut App| {
                    let _ = entity.update(cx, |shell, cx| {
                        shell.navigate_drawer_to_related_target(next_target, cx);
                    });
                },
            )
        };

        let make_tabs = |events_len: usize| {
            vec![
                ResourceDrawerTabDef {
                    id: ResourceDrawerTabId::Overview,
                    label: SharedString::from("Overview"),
                    badge: None,
                },
                ResourceDrawerTabDef {
                    id: ResourceDrawerTabId::Events,
                    label: SharedString::from("Events"),
                    badge: self.events_tab_badge(events_len),
                },
                ResourceDrawerTabDef {
                    id: ResourceDrawerTabId::Yaml,
                    label: SharedString::from("YAML"),
                    badge: None,
                },
            ]
        };

        let filter_events = |kind: &str, name: &str, ns: Option<&str>| -> Vec<&orbit_core::kubernetes::models::EventInfo> {
            self.drawer
                .events
                .iter()
                .filter(|ev| {
                    ev.object_kind.eq_ignore_ascii_case(kind)
                        && ev.object_name == name
                        && ns.is_none_or(|n| ev.namespace == n)
                })
                .collect()
        };

        match target {
            ResourceDrawerTarget::ServiceAccount { name, namespace } => {
                let sa = self
                    .resources
                    .list_views
                    .service_accounts
                    .service_accounts
                    .iter()
                    .find(|item| item.name == *name && item.namespace == *namespace)?;
                let matched_events = filter_events("ServiceAccount", &sa.name, Some(&sa.namespace));
                let tabs = make_tabs(matched_events.len());
                let body = match self.drawer.active_tab {
                    ResourceDrawerTabId::Overview => {
                        views::rbac::render_service_account_drawer_overview(sa, theme)
                    }
                    ResourceDrawerTabId::Events => views::rbac::render_rbac_drawer_events(
                        &matched_events,
                        self.drawer.events_status,
                        self.drawer.events_error.as_deref(),
                        Some(self.drawer_events_refresh_callback(cx)),
                        theme,
                    ),
                    ResourceDrawerTabId::Yaml => {
                        self.render_live_yaml_tab(format!("{}/{}", sa.namespace, sa.name), theme, cx)
                    }
                    ResourceDrawerTabId::RolloutHistory | ResourceDrawerTabId::Custom(_) => {
                        div().into_any_element()
                    }
                };
                Some((
                    SharedString::from(sa.name.clone()),
                    SharedString::from("ServiceAccount"),
                    Some(SharedString::from(sa.namespace.clone())),
                    Some(SharedString::from(sa.age.clone())),
                    None,
                    tabs,
                    body,
                ))
            }
            ResourceDrawerTarget::Role { name, namespace } => {
                let role = self
                    .resources
                    .list_views
                    .roles
                    .roles
                    .iter()
                    .find(|item| item.name == *name && item.namespace == *namespace)?;
                let matched_events = filter_events("Role", &role.name, Some(&role.namespace));
                let tabs = make_tabs(matched_events.len());
                let body = match self.drawer.active_tab {
                    ResourceDrawerTabId::Overview => {
                        views::rbac::render_role_drawer_overview(role, theme)
                    }
                    ResourceDrawerTabId::Events => views::rbac::render_rbac_drawer_events(
                        &matched_events,
                        self.drawer.events_status,
                        self.drawer.events_error.as_deref(),
                        Some(self.drawer_events_refresh_callback(cx)),
                        theme,
                    ),
                    ResourceDrawerTabId::Yaml => self.render_live_yaml_tab(
                        format!("{}/{}", role.namespace, role.name),
                        theme,
                        cx,
                    ),
                    ResourceDrawerTabId::RolloutHistory | ResourceDrawerTabId::Custom(_) => {
                        div().into_any_element()
                    }
                };
                Some((
                    SharedString::from(role.name.clone()),
                    SharedString::from("Role"),
                    Some(SharedString::from(role.namespace.clone())),
                    Some(SharedString::from(role.age.clone())),
                    None,
                    tabs,
                    body,
                ))
            }
            ResourceDrawerTarget::RoleBinding { name, namespace } => {
                let rb = self
                    .resources
                    .list_views
                    .role_bindings
                    .role_bindings
                    .iter()
                    .find(|item| item.name == *name && item.namespace == *namespace)?;
                let matched_events = filter_events("RoleBinding", &rb.name, Some(&rb.namespace));
                let tabs = make_tabs(matched_events.len());
                let body = match self.drawer.active_tab {
                    ResourceDrawerTabId::Overview => {
                        views::rbac::render_role_binding_drawer_overview(rb, on_navigate, theme)
                    }
                    ResourceDrawerTabId::Events => views::rbac::render_rbac_drawer_events(
                        &matched_events,
                        self.drawer.events_status,
                        self.drawer.events_error.as_deref(),
                        Some(self.drawer_events_refresh_callback(cx)),
                        theme,
                    ),
                    ResourceDrawerTabId::Yaml => self.render_live_yaml_tab(
                        format!("{}/{}", rb.namespace, rb.name),
                        theme,
                        cx,
                    ),
                    ResourceDrawerTabId::RolloutHistory | ResourceDrawerTabId::Custom(_) => {
                        div().into_any_element()
                    }
                };
                Some((
                    SharedString::from(rb.name.clone()),
                    SharedString::from("RoleBinding"),
                    Some(SharedString::from(rb.namespace.clone())),
                    Some(SharedString::from(rb.age.clone())),
                    None,
                    tabs,
                    body,
                ))
            }
            ResourceDrawerTarget::ClusterRole { name } => {
                let cr = self
                    .resources
                    .list_views
                    .cluster_roles
                    .cluster_roles
                    .iter()
                    .find(|item| item.name == *name)?;
                let matched_events = filter_events("ClusterRole", &cr.name, None);
                let tabs = make_tabs(matched_events.len());
                let body = match self.drawer.active_tab {
                    ResourceDrawerTabId::Overview => {
                        views::rbac::render_cluster_role_drawer_overview(cr, theme)
                    }
                    ResourceDrawerTabId::Events => views::rbac::render_rbac_drawer_events(
                        &matched_events,
                        self.drawer.events_status,
                        self.drawer.events_error.as_deref(),
                        Some(self.drawer_events_refresh_callback(cx)),
                        theme,
                    ),
                    ResourceDrawerTabId::Yaml => {
                        self.render_live_yaml_tab(format!("ClusterRole/{}", cr.name), theme, cx)
                    }
                    ResourceDrawerTabId::RolloutHistory | ResourceDrawerTabId::Custom(_) => {
                        div().into_any_element()
                    }
                };
                Some((
                    SharedString::from(cr.name.clone()),
                    SharedString::from("ClusterRole"),
                    None,
                    Some(SharedString::from(cr.age.clone())),
                    None,
                    tabs,
                    body,
                ))
            }
            ResourceDrawerTarget::ClusterRoleBinding { name } => {
                let crb = self
                    .resources
                    .list_views
                    .cluster_role_bindings
                    .cluster_role_bindings
                    .iter()
                    .find(|item| item.name == *name)?;
                let matched_events = filter_events("ClusterRoleBinding", &crb.name, None);
                let tabs = make_tabs(matched_events.len());
                let body = match self.drawer.active_tab {
                    ResourceDrawerTabId::Overview => {
                        views::rbac::render_cluster_role_binding_drawer_overview(
                            crb,
                            on_navigate,
                            theme,
                        )
                    }
                    ResourceDrawerTabId::Events => views::rbac::render_rbac_drawer_events(
                        &matched_events,
                        self.drawer.events_status,
                        self.drawer.events_error.as_deref(),
                        Some(self.drawer_events_refresh_callback(cx)),
                        theme,
                    ),
                    ResourceDrawerTabId::Yaml => self.render_live_yaml_tab(
                        format!("ClusterRoleBinding/{}", crb.name),
                        theme,
                        cx,
                    ),
                    ResourceDrawerTabId::RolloutHistory | ResourceDrawerTabId::Custom(_) => {
                        div().into_any_element()
                    }
                };
                Some((
                    SharedString::from(crb.name.clone()),
                    SharedString::from("ClusterRoleBinding"),
                    None,
                    Some(SharedString::from(crb.age.clone())),
                    None,
                    tabs,
                    body,
                ))
            }
            _ => None,
        }
    }

    fn build_cluster_security_drawer_content(
        &self,
        target: &ResourceDrawerTarget,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> Option<DrawerTargetContent> {
        match target {
            ResourceDrawerTarget::Node { name } => {
                let node = self
                    .resources
                    .nodes
                    .nodes
                    .iter()
                    .find(|n| n.name == *name)?;
                let matched_events =
                    views::nodes::filter_events_for_node(&self.drawer.events, node);
                let tabs = vec![
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Overview,
                        label: SharedString::from("Overview"),
                        badge: None,
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Events,
                        label: SharedString::from("Events"),
                        badge: self.events_tab_badge(matched_events.len()),
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Yaml,
                        label: SharedString::from("YAML"),
                        badge: None,
                    },
                ];
                let body = match self.drawer.active_tab {
                    ResourceDrawerTabId::Overview => {
                        views::nodes::render_node_drawer_overview(node, theme)
                    }
                    ResourceDrawerTabId::Events => views::nodes::render_node_drawer_events(
                        &self.drawer.events,
                        self.drawer.events_status,
                        self.drawer.events_error.as_deref(),
                        Some(self.drawer_events_refresh_callback(cx)),
                        node,
                        theme,
                    ),
                    ResourceDrawerTabId::Yaml => {
                        self.render_live_yaml_tab(node.name.clone(), theme, cx)
                    }
                    ResourceDrawerTabId::RolloutHistory | ResourceDrawerTabId::Custom(_) => {
                        div().into_any_element()
                    }
                };
                Some((
                    SharedString::from(node.name.clone()),
                    SharedString::from("Node"),
                    None,
                    Some(SharedString::from(node.uptime.clone())),
                    Some(SharedString::from(node.status.clone())),
                    tabs,
                    body,
                ))
            }
            ResourceDrawerTarget::Namespace { name } => {
                let ns = self
                    .resources
                    .namespaces
                    .namespaces
                    .iter()
                    .find(|n| n.name == *name)?;
                let tabs = vec![
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Overview,
                        label: SharedString::from("Overview"),
                        badge: None,
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Yaml,
                        label: SharedString::from("YAML"),
                        badge: None,
                    },
                ];
                let body = match self.drawer.active_tab {
                    ResourceDrawerTabId::Yaml => {
                        self.render_live_yaml_tab(ns.name.clone(), theme, cx)
                    }
                    _ => views::namespaces::render_namespace_drawer_overview(ns, theme),
                };
                Some((
                    SharedString::from(ns.name.clone()),
                    SharedString::from("Namespace"),
                    None,
                    Some(SharedString::from(ns.age.clone())),
                    Some(SharedString::from(ns.status.clone())),
                    tabs,
                    body,
                ))
            }
            ResourceDrawerTarget::Event {
                uid,
                reason,
                namespace,
                ..
            } => {
                let ev = self.find_event_for_target(uid, reason, namespace)?;
                let tabs = vec![
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Overview,
                        label: SharedString::from("Overview"),
                        badge: None,
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Yaml,
                        label: SharedString::from("YAML"),
                        badge: None,
                    },
                ];
                let body = match self.drawer.active_tab {
                    ResourceDrawerTabId::Yaml => {
                        let formatted = orbit_core::kubernetes::raw::format_event_yaml(ev);
                        let copy_entity = cx.entity().clone();
                        let on_copied = std::rc::Rc::new(
                            move |_copied: SharedString, _w: &mut Window, cx: &mut App| {
                                copy_entity.update(cx, |shell, cx| {
                                    shell.notify_copied(
                                        "Copied YAML",
                                        "Copied YAML manifest to clipboard",
                                        cx,
                                    );
                                });
                            },
                        );
                        render_yaml_viewer(
                            YamlViewerProps {
                                status: YamlLoadStatus::Loaded,
                                yaml_content: Some(&formatted),
                                editor_state: self.yaml_viewer_editor.as_ref(),
                                error_message: None,
                                subtitle: SharedString::from(format!(
                                    "{}/{}",
                                    ev.object_kind, ev.object_name
                                )),
                                on_copied: Some(on_copied),
                                on_retry: None,
                            },
                            theme,
                        )
                    }
                    _ => views::events::render_event_drawer_overview(ev, theme),
                };
                Some((
                    SharedString::from(ev.reason.clone()),
                    SharedString::from("Event"),
                    if ev.namespace.is_empty() {
                        None
                    } else {
                        Some(SharedString::from(ev.namespace.clone()))
                    },
                    Some(SharedString::from(ev.time.clone())),
                    Some(SharedString::from(ev.r#type.clone())),
                    tabs,
                    body,
                ))
            }
            ResourceDrawerTarget::PodSecurity { name, namespace } => {
                let policy = self
                    .resources
                    .pod_security
                    .policies
                    .iter()
                    .find(|p| p.name == *name && p.namespace == *namespace)?;
                let matched_events = views::pod_security::filter_events_for_pod_security(
                    &self.drawer.events,
                    policy,
                );
                let tabs = vec![
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Overview,
                        label: SharedString::from("Overview"),
                        badge: None,
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Events,
                        label: SharedString::from("Events"),
                        badge: self.events_tab_badge(matched_events.len()),
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Yaml,
                        label: SharedString::from("YAML"),
                        badge: None,
                    },
                ];
                let body = match self.drawer.active_tab {
                    ResourceDrawerTabId::Overview => {
                        views::pod_security::render_pod_security_drawer_overview(policy, theme)
                    }
                    ResourceDrawerTabId::Events => {
                        views::pod_security::render_pod_security_drawer_events(
                            &matched_events,
                            self.drawer.events_status,
                            self.drawer.events_error.as_deref(),
                            Some(self.drawer_events_refresh_callback(cx)),
                            theme,
                        )
                    }
                    ResourceDrawerTabId::Yaml => self.render_live_yaml_tab(
                        format!("Namespace/{}", policy.namespace),
                        theme,
                        cx,
                    ),
                    ResourceDrawerTabId::RolloutHistory | ResourceDrawerTabId::Custom(_) => {
                        div().into_any_element()
                    }
                };
                Some((
                    SharedString::from(policy.name.clone()),
                    SharedString::from("PodSecurity"),
                    Some(SharedString::from(policy.namespace.clone())),
                    Some(SharedString::from(policy.last_updated.clone())),
                    Some(SharedString::from(policy.status.clone())),
                    tabs,
                    body,
                ))
            }
            ResourceDrawerTarget::ResourceQuota { name, namespace }
            | ResourceDrawerTarget::LimitRange { name, namespace } => {
                let target_kind = target.kind();
                let policy = self.resources.resource_quotas.policies.iter().find(|p| {
                    p.kind.eq_ignore_ascii_case(target_kind)
                        && p.name == *name
                        && p.namespace == *namespace
                })?;
                let matched_events = views::resource_quotas::filter_events_for_resource_policy(
                    &self.drawer.events,
                    policy,
                );
                let tabs = vec![
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Overview,
                        label: SharedString::from("Overview"),
                        badge: None,
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Events,
                        label: SharedString::from("Events"),
                        badge: self.events_tab_badge(matched_events.len()),
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Yaml,
                        label: SharedString::from("YAML"),
                        badge: None,
                    },
                ];
                let body = match self.drawer.active_tab {
                    ResourceDrawerTabId::Overview => {
                        views::resource_quotas::render_resource_policy_drawer_overview(
                            policy, theme,
                        )
                    }
                    ResourceDrawerTabId::Events => {
                        views::resource_quotas::render_resource_policy_drawer_events(
                            &matched_events,
                            self.drawer.events_status,
                            self.drawer.events_error.as_deref(),
                            Some(self.drawer_events_refresh_callback(cx)),
                            theme,
                        )
                    }
                    ResourceDrawerTabId::Yaml => self.render_live_yaml_tab(
                        format!("{}/{}", policy.namespace, policy.name),
                        theme,
                        cx,
                    ),
                    ResourceDrawerTabId::RolloutHistory | ResourceDrawerTabId::Custom(_) => {
                        div().into_any_element()
                    }
                };
                Some((
                    SharedString::from(policy.name.clone()),
                    SharedString::from(policy.kind.clone()),
                    Some(SharedString::from(policy.namespace.clone())),
                    Some(SharedString::from(policy.last_updated.clone())),
                    Some(SharedString::from(policy.status.clone())),
                    tabs,
                    body,
                ))
            }
            ResourceDrawerTarget::AdmissionWebhook { is_mutating, name } => {
                let target_kind = if *is_mutating {
                    "MutatingWebhookConfiguration"
                } else {
                    "ValidatingWebhookConfiguration"
                };
                let policy = self
                    .resources
                    .list_views
                    .admission_webhooks
                    .policies
                    .iter()
                    .find(|p| p.kind.eq_ignore_ascii_case(target_kind) && p.name == *name)?;
                let matched_events = views::admission_webhooks::filter_events_for_admission_webhook(
                    &self.drawer.events,
                    policy,
                );
                let tabs = vec![
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Overview,
                        label: SharedString::from("Overview"),
                        badge: None,
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Events,
                        label: SharedString::from("Events"),
                        badge: self.events_tab_badge(matched_events.len()),
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Yaml,
                        label: SharedString::from("YAML"),
                        badge: None,
                    },
                ];
                let body = match self.drawer.active_tab {
                    ResourceDrawerTabId::Overview => {
                        views::admission_webhooks::render_admission_webhook_drawer_overview(
                            policy, theme,
                        )
                    }
                    ResourceDrawerTabId::Events => {
                        views::admission_webhooks::render_admission_webhook_drawer_events(
                            &matched_events,
                            self.drawer.events_status,
                            self.drawer.events_error.as_deref(),
                            Some(self.drawer_events_refresh_callback(cx)),
                            theme,
                        )
                    }
                    ResourceDrawerTabId::Yaml => self.render_live_yaml_tab(
                        format!("{}/{}", policy.kind, policy.name),
                        theme,
                        cx,
                    ),
                    ResourceDrawerTabId::RolloutHistory | ResourceDrawerTabId::Custom(_) => {
                        div().into_any_element()
                    }
                };
                Some((
                    SharedString::from(policy.name.clone()),
                    SharedString::from(policy.kind.clone()),
                    None,
                    Some(SharedString::from(policy.last_updated.clone())),
                    Some(SharedString::from(policy.status.clone())),
                    tabs,
                    body,
                ))
            }
            ResourceDrawerTarget::SecurityPolicy {
                kind,
                name,
                namespace,
            } => {
                let policy = self
                    .resources
                    .list_views
                    .security_overview
                    .policies
                    .iter()
                    .find(|p| {
                        p.kind.eq_ignore_ascii_case(kind)
                            && p.name == *name
                            && p.namespace == *namespace
                    })?;
                let matched_events = views::security_overview::filter_events_for_security_policy(
                    &self.drawer.events,
                    policy,
                );
                let tabs = vec![
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Overview,
                        label: SharedString::from("Overview"),
                        badge: None,
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Events,
                        label: SharedString::from("Events"),
                        badge: self.events_tab_badge(matched_events.len()),
                    },
                    ResourceDrawerTabDef {
                        id: ResourceDrawerTabId::Yaml,
                        label: SharedString::from("YAML"),
                        badge: None,
                    },
                ];
                let body = match self.drawer.active_tab {
                    ResourceDrawerTabId::Overview => {
                        views::security_overview::render_security_policy_drawer_overview(
                            policy, theme,
                        )
                    }
                    ResourceDrawerTabId::Events => {
                        views::security_overview::render_security_policy_drawer_events(
                            &matched_events,
                            self.drawer.events_status,
                            self.drawer.events_error.as_deref(),
                            Some(self.drawer_events_refresh_callback(cx)),
                            theme,
                        )
                    }
                    ResourceDrawerTabId::Yaml => self.render_live_yaml_tab(
                        format!("{}/{}", policy.kind, policy.name),
                        theme,
                        cx,
                    ),
                    ResourceDrawerTabId::RolloutHistory | ResourceDrawerTabId::Custom(_) => {
                        div().into_any_element()
                    }
                };
                let ns_opt = if policy.namespace.is_empty() || policy.namespace == "-" {
                    None
                } else {
                    Some(SharedString::from(policy.namespace.clone()))
                };
                Some((
                    SharedString::from(policy.name.clone()),
                    SharedString::from(policy.kind.clone()),
                    ns_opt,
                    Some(SharedString::from(policy.last_updated.clone())),
                    Some(SharedString::from(policy.status.clone())),
                    tabs,
                    body,
                ))
            }
            _ => None,
        }
    }

    pub(crate) fn render_active_drawer(
        &mut self,
        window_width: f32,
        theme: &OrbitTheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.drawer.is_open {
            return None;
        }
        if self.drawer.active_tab == ResourceDrawerTabId::Yaml {
            if let Some(ResourceDrawerTarget::Event {
                uid,
                reason,
                namespace,
                ..
            }) = self.drawer.target.as_ref()
            {
                if let Some(ev) = self.find_event_for_target(uid, reason, namespace) {
                    let formatted = orbit_core::kubernetes::raw::format_event_yaml(ev);
                    self.sync_yaml_viewer_editor_text(&formatted, window, cx);
                }
            } else if self.drawer.yaml_status == YamlLoadStatus::Loaded
                && let Some(yaml) = self.drawer.yaml_content.clone()
            {
                self.sync_yaml_viewer_editor_text(&yaml, window, cx);
            }
        } else if matches!(
            self.drawer.target,
            Some(ResourceDrawerTarget::HelmRelease { .. })
        ) && let Some(detail) = self.drawer.helm_detail.clone()
        {
            match &self.drawer.active_tab {
                ResourceDrawerTabId::Custom(id) if id.as_ref() == "values" => {
                    let yaml = match self.drawer.helm_values_mode {
                        crate::components::HelmValuesMode::UserSupplied => {
                            detail.user_values_yaml.as_str()
                        }
                        crate::components::HelmValuesMode::Computed => {
                            detail.computed_values_yaml.as_str()
                        }
                    };
                    if !yaml.trim().is_empty() {
                        self.sync_yaml_viewer_editor_text(yaml, window, cx);
                    }
                }
                ResourceDrawerTabId::Custom(id)
                    if id.as_ref() == "manifests" && !detail.manifest.trim().is_empty() =>
                {
                    self.sync_yaml_viewer_editor_text(&detail.manifest, window, cx);
                }
                _ => {}
            }
        }
        let target = self.drawer.target.as_ref()?.clone();
        let context_header = self.render_drawer_context_header(&target, theme, cx);
        let fallback_content = |shell: &Self| -> Option<DrawerTargetContent> {
            let (kind_str, ns, name) = target.context_query_scope()?;
            let is_loading = shell.is_target_kind_idle_or_loading(&target);
            let tabs = vec![
                ResourceDrawerTabDef {
                    id: ResourceDrawerTabId::Overview,
                    label: SharedString::from("Overview"),
                    badge: None,
                },
                ResourceDrawerTabDef {
                    id: ResourceDrawerTabId::Events,
                    label: SharedString::from("Events"),
                    badge: shell.events_tab_badge(shell.drawer.events.len()),
                },
                ResourceDrawerTabDef {
                    id: ResourceDrawerTabId::Yaml,
                    label: SharedString::from("YAML"),
                    badge: None,
                },
            ];
            let body = if is_loading {
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap_2()
                    .py_4()
                    .child(gpui::component::spinner::Spinner::new().xsmall())
                    .child(
                        crate::theme::apply_text_step(div(), theme.typography.size_xs)
                            .text_color(theme.text.muted)
                            .child(format!("Loading {kind_str}/{name}...")),
                    )
                    .into_any_element()
            } else {
                gpui::component::alert::Alert::warning(
                    "drawer-resource-not-found",
                    format!("Resource not found in namespace '{ns}'"),
                )
                .xsmall()
                .into_any_element()
            };
            Some((
                SharedString::from(name),
                SharedString::from(kind_str),
                Some(SharedString::from(ns)),
                None,
                None,
                tabs,
                body,
            ))
        };
        let (title, kind, namespace, age, status, tabs, raw_body) = self
            .build_drawer_target_content(&target, theme, cx)
            .or_else(|| {
                if self.drawer.navigated_via_relationship
                    || self.is_target_kind_idle_or_loading(&target)
                {
                    fallback_content(self)
                } else {
                    None
                }
            })?;
        let body = if let Some(ctx_el) = context_header {
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap_4()
                .child(ctx_el)
                .child(raw_body)
                .into_any_element()
        } else {
            raw_body
        };

        let tab_entity = cx.entity().clone();
        let on_select_tab = std::rc::Rc::new(
            move |tab: ResourceDrawerTabId, _w: &mut Window, cx: &mut App| {
                tab_entity.update(cx, |shell, cx| {
                    shell.select_drawer_tab(tab.clone(), cx);
                });
            },
        );
        let close_entity = cx.entity().clone();
        let on_close = std::rc::Rc::new(move |_w: &mut Window, cx: &mut App| {
            close_entity.update(cx, |shell, cx| {
                shell.dismiss_resource_drawer(cx);
            });
        });
        let resize_entity = cx.entity().clone();
        let on_start_resize = std::rc::Rc::new(move |_w: &mut Window, cx: &mut App| {
            resize_entity.update(cx, |shell, cx| {
                shell.drawer.start_resize();
                cx.notify();
            });
        });
        let copy_title_entity = cx.entity().clone();
        let on_copied_title =
            std::rc::Rc::new(move |copied: SharedString, _w: &mut Window, cx: &mut App| {
                copy_title_entity.update(cx, |shell, cx| {
                    shell.notify_copied("Copied Name", format!("Copied {copied} to clipboard"), cx);
                });
            });

        let header_action: Option<AnyElement> = match &target {
            ResourceDrawerTarget::Node { name } => {
                let node = self
                    .resources
                    .nodes
                    .nodes
                    .iter()
                    .find(|n| n.name == *name)?;
                let is_cordoned = node.is_cordoned;
                let node_status = node.status.clone();
                let pods_count = node.pods_count;

                let cordon_entity = cx.entity().clone();
                let cordon_name = name.clone();
                let cordon_btn = gpui::component::button::Button::new("node-drawer-cordon-btn")
                    .outline()
                    .xsmall()
                    .label(if is_cordoned { "Uncordon" } else { "Cordon" })
                    .on_click(move |_, window, cx| {
                        let n = cordon_name.clone();
                        cordon_entity.update(cx, |shell, cx| {
                            if is_cordoned {
                                shell.open_uncordon_confirm_modal(n, window, cx);
                            } else {
                                shell.open_cordon_confirm_modal(n, window, cx);
                            }
                        });
                    });

                let drain_entity = cx.entity().clone();
                let drain_name = name.clone();
                let drain_btn = gpui::component::button::Button::new("node-drawer-drain-btn")
                    .outline()
                    .xsmall()
                    .label("Drain")
                    .on_click(move |_, window, cx| {
                        let n = drain_name.clone();
                        let s = node_status.clone();
                        drain_entity.update(cx, |shell, cx| {
                            shell.open_node_drain_modal(n, s, pods_count, window, cx);
                        });
                    });

                let mut row = div().flex().items_center().gap(gpui::px(6.0));
                if is_cordoned {
                    row = row.child(
                        div()
                            .px(gpui::px(6.0))
                            .py(gpui::px(1.0))
                            .rounded(gpui::px(4.0))
                            .bg(theme.semantic.warning.soft)
                            .text_color(theme.semantic.warning.solid)
                            .text_size(gpui::px(11.0))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .child("Cordoned"),
                    );
                }
                Some(row.child(cordon_btn).child(drain_btn).into_any_element())
            }
            ResourceDrawerTarget::Pod { name, namespace } => {
                let exec_entity = cx.entity().clone();
                let pod_name = name.clone();
                let pod_ns = namespace.clone();
                Some(
                    gpui::component::button::Button::new("pod-drawer-exec-shell-btn")
                        .outline()
                        .xsmall()
                        .label("Exec / Shell")
                        .on_click(move |_, window, cx| {
                            let ns = pod_ns.clone();
                            let pod = pod_name.clone();
                            exec_entity.update(cx, |shell, cx| {
                                shell.open_pod_terminal(ns, pod, None, window, cx);
                            });
                        })
                        .into_any_element(),
                )
            }
            _ => None,
        };

        let back_label = self
            .drawer
            .back_button_label()
            .map(SharedString::from);
        let back_entity = cx.entity().clone();
        let on_navigate_back = back_label.as_ref().map(|_| {
            let e = back_entity.clone();
            std::rc::Rc::new(move |_w: &mut Window, cx: &mut App| {
                e.update(cx, |shell, cx| {
                    shell.navigate_drawer_back(cx);
                });
            }) as crate::components::resource_drawer::DrawerActionCallback
        });

        render_resource_drawer(
            true,
            Some(ResourceDrawerProps {
                title,
                kind,
                namespace,
                age,
                status,
                tabs,
                active_tab: self.drawer.active_tab.clone(),
                width: self.drawer.width,
                window_width,
                on_select_tab,
                on_close,
                on_start_resize,
                on_copied_title: Some(on_copied_title),
                back_label,
                on_navigate_back,
                header_action,
                body,
            }),
            theme,
        )
    }

    pub(super) fn render_rollout_history_drawer_tab(
        &self,
        kind: &str,
        namespace: &str,
        name: &str,
        deployment_paused: Option<bool>,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let entity = cx.entity().clone();
        let on_refresh: crate::components::RolloutVoidCallback = {
            let e = entity.clone();
            std::rc::Rc::new(move |_: &mut Window, cx: &mut App| {
                e.update(cx, |shell, cx| {
                    let cid = shell.state.active_cluster_id.clone();
                    if let Some(cmd) = shell.drawer.retry_rollout_history(cid.as_deref()) {
                        shell.dispatch_command(cmd);
                    }
                    cx.notify();
                });
            })
        };

        let on_toggle_pause = deployment_paused.map(|is_paused| {
            let e = entity.clone();
            let ns = namespace.to_string();
            let n = name.to_string();
            let cb: crate::components::RolloutVoidCallback =
                std::rc::Rc::new(move |_: &mut Window, cx: &mut App| {
                    let ns = ns.clone();
                    let n = n.clone();
                    e.update(cx, |shell, cx| {
                        shell.toggle_deployment_paused(ns, n, !is_paused, cx);
                    });
                });
            cb
        });

        let snapshot = self
            .drawer
            .rollout_snapshot
            .as_ref()
            .filter(|s| s.kind == kind && s.namespace == namespace && s.name == name);
        let snapshot_for_cb = snapshot.cloned();

        let on_rollback: crate::components::RolloutRevisionCallback = {
            let e = entity.clone();
            std::rc::Rc::new(
                move |rev: &orbit_core::kubernetes::rollouts::RolloutRevisionInfo,
                      _: &mut Window,
                      cx: &mut App| {
                    let Some(snap) = snapshot_for_cb.as_ref() else {
                        return;
                    };
                    let snap = snap.clone();
                    let target = rev.clone();
                    e.update(cx, |shell, cx| {
                        shell.open_rollback_diff_modal(&snap, target, cx);
                    });
                },
            )
        };

        crate::components::render_rollout_history_tab(
            self.drawer.rollout_status,
            snapshot,
            self.drawer.rollout_error.as_deref(),
            theme,
            crate::components::RolloutHistoryCallbacks {
                on_refresh,
                on_toggle_pause,
                on_rollback,
            },
        )
    }
}
