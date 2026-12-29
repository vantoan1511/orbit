use crate::navigation::WorkspaceView;
use orbit_core::config::OrbitConfig;

use super::*;

/// Aggregates all cluster-scoped Kubernetes resource view states owned by `OrbitShell`.
#[derive(Debug, Clone, Default)]
pub struct WorkspaceResourcesState {
    pub watch_generation: u64,
    pub last_synced_watch_cluster: Option<String>,
    pub last_synced_watch_generation: u64,
    pub last_synced_watch_kinds: Vec<WatchResourceKind>,
    pub overview: ClusterOverviewState,
    pub workloads_overview: WorkloadsOverviewState,
    pub namespaces: NamespaceFilterState,
    pub namespaces_view: NamespacesViewState,
    pub deployments: DeploymentsState,
    pub statefulsets: StatefulSetsState,
    pub daemonsets: DaemonSetsState,
    pub replicasets: ReplicaSetsState,
    pub jobs: JobsState,
    pub cronjobs: CronJobsState,
    pub pods: PodsState,
    pub services: ServicesState,
    pub ingresses: IngressesState,
    pub port_forwards: PortForwardsState,
    pub configmaps: ConfigMapsState,
    pub secrets: SecretsState,
    pub persistent_volumes: PersistentVolumesState,
    pub persistent_volume_claims: PersistentVolumeClaimsState,
    pub network_policies: NetworkPoliciesState,
    pub storage_overview: StorageOverviewState,
    pub pod_security: PodSecurityState,
    pub resource_quotas: ResourceQuotasState,
    pub list_views: ClusterListViews,
    pub nodes: NodesState,
    pub events: EventsState,
    pub crds: CrdsState,
    pub dynamic_resources: DynamicResourcesState,
    pub helm_releases: HelmReleasesState,
    pub optimistic: OptimisticMutationsState,
}

impl WorkspaceResourcesState {
    pub fn from_config(config: &OrbitConfig) -> Self {
        Self {
            namespaces: NamespaceFilterState::from_config(config),
            ..Self::default()
        }
    }

    pub fn begin_watch_session(&mut self) -> u64 {
        self.optimistic.clear();
        self.watch_generation = self.watch_generation.wrapping_add(1);
        let wg = self.watch_generation;
        self.last_synced_watch_cluster = None;
        self.last_synced_watch_generation = 0;
        self.last_synced_watch_kinds.clear();
        self.namespaces.watch_generation = wg;
        self.deployments.watch_generation = wg;
        self.statefulsets.watch_generation = wg;
        self.daemonsets.watch_generation = wg;
        self.replicasets.watch_generation = wg;
        self.jobs.watch_generation = wg;
        self.cronjobs.watch_generation = wg;
        self.pods.watch_generation = wg;
        self.services.watch_generation = wg;
        self.ingresses.watch_generation = wg;
        self.configmaps.watch_generation = wg;
        self.secrets.watch_generation = wg;
        self.persistent_volumes.watch_generation = wg;
        self.persistent_volume_claims.watch_generation = wg;
        self.network_policies.watch_generation = wg;
        self.pod_security.watch_generation = wg;
        self.resource_quotas.watch_generation = wg;
        self.list_views.hpas.watch_generation = wg;
        self.list_views.storage_classes.watch_generation = wg;
        self.list_views.security_overview.watch_generation = wg;
        self.list_views.admission_webhooks.watch_generation = wg;
        self.list_views.service_accounts.watch_generation = wg;
        self.list_views.roles.watch_generation = wg;
        self.list_views.role_bindings.watch_generation = wg;
        self.list_views.cluster_roles.watch_generation = wg;
        self.list_views.cluster_role_bindings.watch_generation = wg;
        self.nodes.watch_generation = wg;
        self.events.watch_generation = wg;
        wg
    }

    pub fn reset_all_for_disconnect(&mut self) {
        self.watch_generation = self.watch_generation.wrapping_add(1);
        self.last_synced_watch_cluster = None;
        self.last_synced_watch_generation = 0;
        self.last_synced_watch_kinds.clear();
        self.overview.reset_for_disconnected();
        self.workloads_overview.reset_for_disconnected();
        self.namespaces.reset_for_disconnected();
        self.namespaces_view.reset_for_disconnected();
        self.deployments.reset_for_disconnected();
        self.statefulsets.reset_for_disconnected();
        self.daemonsets.reset_for_disconnected();
        self.replicasets.reset_for_disconnected();
        self.jobs.reset_for_disconnected();
        self.cronjobs.reset_for_disconnected();
        self.pods.reset_for_disconnected();
        self.services.reset_for_disconnected();
        self.ingresses.reset_for_disconnected();
        self.port_forwards.reset_for_disconnected();
        self.configmaps.reset_for_disconnected();
        self.secrets.reset_for_disconnected();
        self.persistent_volumes.reset_for_disconnected();
        self.persistent_volume_claims.reset_for_disconnected();
        self.network_policies.reset_for_disconnected();
        self.storage_overview.reset_for_disconnected();
        self.pod_security.reset_for_disconnected();
        self.resource_quotas.reset_for_disconnected();
        self.nodes.reset_for_disconnected();
        self.events.reset_for_disconnected();
        self.crds.reset_for_disconnected();
        self.dynamic_resources.reset_for_disconnected();
        self.helm_releases.reset_for_disconnected();
        self.list_views.reset_for_disconnected();
        self.optimistic.clear();
    }

    pub fn load_command_for_active_view(
        &mut self,
        state: &ClusterSwitcherState,
        active_view: Option<WorkspaceView>,
    ) -> Option<ClusterBridgeCommand> {
        let view = active_view?;
        let ClusterConnectionState::Connected { cluster_id, .. } = &state.connection_state else {
            return None;
        };
        match view {
            WorkspaceView::WorkloadsOverview
                if self.workloads_overview.needs_load_for_cluster(cluster_id) =>
            {
                Some(self.workloads_overview.begin_load_for_cluster(cluster_id))
            }
            WorkspaceView::Namespaces if self.namespaces.needs_load_for_cluster(cluster_id) => {
                Some(self.namespaces.begin_load_for_cluster(cluster_id))
            }
            WorkspaceView::Deployments if self.deployments.needs_load_for_cluster(cluster_id) => {
                Some(self.deployments.begin_load_for_cluster(cluster_id))
            }
            WorkspaceView::StatefulSets if self.statefulsets.needs_load_for_cluster(cluster_id) => {
                Some(self.statefulsets.begin_load_for_cluster(cluster_id))
            }
            WorkspaceView::DaemonSets if self.daemonsets.needs_load_for_cluster(cluster_id) => {
                Some(self.daemonsets.begin_load_for_cluster(cluster_id))
            }
            WorkspaceView::ReplicaSets if self.replicasets.needs_load_for_cluster(cluster_id) => {
                Some(self.replicasets.begin_load_for_cluster(cluster_id))
            }
            WorkspaceView::Jobs if self.jobs.needs_load_for_cluster(cluster_id) => {
                Some(self.jobs.begin_load_for_cluster(cluster_id))
            }
            WorkspaceView::CronJobs if self.cronjobs.needs_load_for_cluster(cluster_id) => {
                Some(self.cronjobs.begin_load_for_cluster(cluster_id))
            }
            WorkspaceView::Pods if self.pods.needs_load_for_cluster(cluster_id) => {
                Some(self.pods.begin_load_for_cluster(cluster_id))
            }
            WorkspaceView::Services if self.services.needs_load_for_cluster(cluster_id) => {
                Some(self.services.begin_load_for_cluster(cluster_id))
            }
            WorkspaceView::Ingresses if self.ingresses.needs_load_for_cluster(cluster_id) => {
                Some(self.ingresses.begin_load_for_cluster(cluster_id))
            }
            WorkspaceView::PortForward if self.port_forwards.needs_load_for_cluster(cluster_id) => {
                Some(self.port_forwards.begin_load_for_cluster(cluster_id))
            }
            WorkspaceView::ConfigMaps if self.configmaps.needs_load_for_cluster(cluster_id) => {
                Some(self.configmaps.begin_load_for_cluster(cluster_id))
            }
            WorkspaceView::Secrets if self.secrets.needs_load_for_cluster(cluster_id) => {
                Some(self.secrets.begin_load_for_cluster(cluster_id))
            }
            WorkspaceView::PersistentVolumes
                if self.persistent_volumes.needs_load_for_cluster(cluster_id) =>
            {
                Some(self.persistent_volumes.begin_load_for_cluster(cluster_id))
            }
            WorkspaceView::PersistentVolumeClaims
                if self
                    .persistent_volume_claims
                    .needs_load_for_cluster(cluster_id) =>
            {
                Some(
                    self.persistent_volume_claims
                        .begin_load_for_cluster(cluster_id),
                )
            }
            WorkspaceView::NetworkPolicies
                if self.network_policies.needs_load_for_cluster(cluster_id) =>
            {
                Some(self.network_policies.begin_load_for_cluster(cluster_id))
            }
            WorkspaceView::StorageOverview
                if self.storage_overview.needs_load_for_cluster(cluster_id) =>
            {
                Some(self.storage_overview.begin_load_for_cluster(cluster_id))
            }
            WorkspaceView::PodSecurity if self.pod_security.needs_load_for_cluster(cluster_id) => {
                Some(self.pod_security.begin_load_for_cluster(cluster_id))
            }
            WorkspaceView::ResourceQuotas
                if self.resource_quotas.needs_load_for_cluster(cluster_id) =>
            {
                Some(self.resource_quotas.begin_load_for_cluster(cluster_id))
            }
            WorkspaceView::Nodes if self.nodes.needs_load_for_cluster(cluster_id) => {
                Some(self.nodes.begin_load_for_cluster(cluster_id))
            }
            WorkspaceView::Events if self.events.needs_load_for_cluster(cluster_id) => {
                Some(self.events.begin_load_for_cluster(cluster_id))
            }
            WorkspaceView::CustomResourceDefinitions
                if self.crds.needs_load_for_cluster(cluster_id) =>
            {
                Some(self.crds.begin_load_for_cluster(cluster_id, false))
            }
            WorkspaceView::HelmReleases
                if self.helm_releases.needs_load_for_cluster(cluster_id) =>
            {
                let selected = self
                    .namespaces
                    .view_filter(WorkspaceView::HelmReleases)
                    .selected;
                let namespaces = if selected.is_empty() {
                    None
                } else {
                    Some(selected.to_vec())
                };
                Some(
                    self.helm_releases
                        .begin_load_for_cluster(cluster_id, namespaces),
                )
            }
            _ => self.list_views.load_command(view, cluster_id),
        }
    }

    /// Dispatches non-blocking background loads for any Search Everywhere resource
    /// collections that have not yet been loaded for `cluster_id`.
    pub fn begin_search_everywhere_loads(&mut self, cluster_id: &str) -> Vec<ClusterBridgeCommand> {
        let mut commands = Vec::new();
        macro_rules! load_if_needed {
            ($state:expr) => {
                if $state.needs_load_for_cluster(cluster_id) {
                    commands.push($state.begin_load_for_cluster(cluster_id));
                }
            };
        }
        load_if_needed!(self.pods);
        load_if_needed!(self.deployments);
        load_if_needed!(self.statefulsets);
        load_if_needed!(self.daemonsets);
        load_if_needed!(self.replicasets);
        load_if_needed!(self.jobs);
        load_if_needed!(self.cronjobs);
        load_if_needed!(self.services);
        load_if_needed!(self.ingresses);
        load_if_needed!(self.network_policies);
        load_if_needed!(self.configmaps);
        load_if_needed!(self.secrets);
        load_if_needed!(self.persistent_volumes);
        load_if_needed!(self.persistent_volume_claims);
        load_if_needed!(self.nodes);
        load_if_needed!(self.resource_quotas);
        load_if_needed!(self.list_views.hpas);
        load_if_needed!(self.list_views.storage_classes);
        load_if_needed!(self.list_views.admission_webhooks);
        load_if_needed!(self.list_views.service_accounts);
        load_if_needed!(self.list_views.roles);
        load_if_needed!(self.list_views.role_bindings);
        load_if_needed!(self.list_views.cluster_roles);
        load_if_needed!(self.list_views.cluster_role_bindings);
        commands
    }

    pub fn is_loading_search_resources(&self) -> bool {
        self.pods.status == PodsLoadStatus::Loading
            || self.deployments.status == DeploymentsLoadStatus::Loading
            || self.services.status == ServicesLoadStatus::Loading
            || self.nodes.status == NodesLoadStatus::Loading
            || self.configmaps.status == ConfigMapsLoadStatus::Loading
            || self.secrets.status == SecretsLoadStatus::Loading
            || self.ingresses.status == IngressesLoadStatus::Loading
    }

    pub fn sidebar_badge_count(&self, view: WorkspaceView, is_connected: bool) -> Option<usize> {
        if !is_connected {
            return None;
        }
        match view {
            WorkspaceView::Nodes => {
                (self.nodes.status == NodesLoadStatus::Loaded).then_some(self.nodes.nodes.len())
            }
            WorkspaceView::Namespaces => (self.namespaces.status == NamespaceLoadStatus::Loaded)
                .then_some(self.namespaces.namespaces.len()),
            WorkspaceView::Events => {
                (self.events.status == EventsLoadStatus::Loaded).then_some(self.events.events.len())
            }
            WorkspaceView::Pods => {
                (self.pods.status == PodsLoadStatus::Loaded).then_some(self.pods.pods.len())
            }
            WorkspaceView::Deployments => (self.deployments.status
                == DeploymentsLoadStatus::Loaded)
                .then_some(self.deployments.deployments.len()),
            WorkspaceView::StatefulSets => (self.statefulsets.status
                == StatefulSetsLoadStatus::Loaded)
                .then_some(self.statefulsets.statefulsets.len()),
            WorkspaceView::DaemonSets => (self.daemonsets.status == DaemonSetsLoadStatus::Loaded)
                .then_some(self.daemonsets.daemonsets.len()),
            WorkspaceView::ReplicaSets => (self.replicasets.status
                == ReplicaSetsLoadStatus::Loaded)
                .then_some(self.replicasets.replicasets.len()),
            WorkspaceView::Jobs => {
                (self.jobs.status == JobsLoadStatus::Loaded).then_some(self.jobs.jobs.len())
            }
            WorkspaceView::CronJobs => (self.cronjobs.status == CronJobsLoadStatus::Loaded)
                .then_some(self.cronjobs.cronjobs.len()),
            WorkspaceView::Hpas => (self.list_views.hpas.status == HpasLoadStatus::Loaded)
                .then_some(self.list_views.hpas.hpas.len()),
            WorkspaceView::Services => (self.services.status == ServicesLoadStatus::Loaded)
                .then_some(self.services.services.len()),
            WorkspaceView::Ingresses => (self.ingresses.status == IngressesLoadStatus::Loaded)
                .then_some(self.ingresses.ingresses.len()),
            WorkspaceView::PortForward => (self.port_forwards.status
                == PortForwardsLoadStatus::Loaded)
                .then_some(self.port_forwards.port_forwards.len()),
            WorkspaceView::PersistentVolumes => (self.persistent_volumes.status
                == PersistentVolumesLoadStatus::Loaded)
                .then_some(self.persistent_volumes.persistent_volumes.len()),
            WorkspaceView::PersistentVolumeClaims => (self.persistent_volume_claims.status
                == PersistentVolumeClaimsLoadStatus::Loaded)
                .then_some(self.persistent_volume_claims.persistent_volume_claims.len()),
            WorkspaceView::StorageClasses => (self.list_views.storage_classes.status
                == StorageClassesLoadStatus::Loaded)
                .then_some(self.list_views.storage_classes.classes.len()),
            WorkspaceView::ConfigMaps => (self.configmaps.status == ConfigMapsLoadStatus::Loaded)
                .then_some(self.configmaps.configmaps.len()),
            WorkspaceView::Secrets => (self.secrets.status == SecretsLoadStatus::Loaded)
                .then_some(self.secrets.secrets.len()),
            WorkspaceView::NetworkPolicies => (self.network_policies.status
                == NetworkPoliciesLoadStatus::Loaded)
                .then_some(self.network_policies.network_policies.len()),
            WorkspaceView::PodSecurity => (self.pod_security.status
                == PodSecurityLoadStatus::Loaded)
                .then_some(self.pod_security.policies.len()),
            WorkspaceView::ResourceQuotas => (self.resource_quotas.status
                == ResourceQuotasLoadStatus::Loaded)
                .then_some(self.resource_quotas.policies.len()),
            WorkspaceView::AdmissionWebhooks => (self.list_views.admission_webhooks.status
                == AdmissionWebhooksLoadStatus::Loaded)
                .then_some(self.list_views.admission_webhooks.policies.len()),
            WorkspaceView::ServiceAccounts => (self.list_views.service_accounts.status
                == ServiceAccountsLoadStatus::Loaded)
                .then_some(self.list_views.service_accounts.service_accounts.len()),
            WorkspaceView::Roles => (self.list_views.roles.status == RolesLoadStatus::Loaded)
                .then_some(self.list_views.roles.roles.len()),
            WorkspaceView::RoleBindings => (self.list_views.role_bindings.status
                == RoleBindingsLoadStatus::Loaded)
                .then_some(self.list_views.role_bindings.role_bindings.len()),
            WorkspaceView::ClusterRoles => (self.list_views.cluster_roles.status
                == ClusterRolesLoadStatus::Loaded)
                .then_some(self.list_views.cluster_roles.cluster_roles.len()),
            WorkspaceView::ClusterRoleBindings => (self.list_views.cluster_role_bindings.status
                == ClusterRoleBindingsLoadStatus::Loaded)
                .then_some(
                    self.list_views
                        .cluster_role_bindings
                        .cluster_role_bindings
                        .len(),
                ),
            WorkspaceView::CustomResourceDefinitions => {
                (self.crds.status == CrdsLoadStatus::Loaded).then_some(self.crds.crds.len())
            }
            WorkspaceView::HelmReleases => self.helm_releases.badge_count(),
            WorkspaceView::Overview
            | WorkspaceView::WorkloadsOverview
            | WorkspaceView::StorageOverview
            | WorkspaceView::SecurityOverview => None,
        }
    }

    pub fn row_key_for_resource(kind: &str, namespace: &str, name: &str) -> String {
        let ns = namespace.trim();
        match kind {
            "ResourceQuota" | "LimitRange" => format!("{kind}/{ns}/{name}"),
            "AdmissionWebhook"
            | "ValidatingWebhookConfiguration"
            | "MutatingWebhookConfiguration" => format!("{kind}/{name}"),
            "PersistentVolume"
            | "StorageClass"
            | "Namespace"
            | "Node"
            | "ClusterRole"
            | "ClusterRoleBinding" => name.to_string(),
            _ if ns.is_empty() => name.to_string(),
            _ => namespaced_key(ns, name),
        }
    }

    pub fn resolve_bulk_target_kind_and_ns<'a>(
        target: &'a BulkActionTarget,
        default_kind: &'a str,
    ) -> (&'a str, &'a str) {
        (
            target.kind.as_deref().unwrap_or(default_kind),
            target.namespace.as_deref().unwrap_or_default().trim(),
        )
    }

    pub fn table_mut_for_kind(
        &mut self,
        kind: &str,
    ) -> Option<&mut crate::components::data_table::DataTableState> {
        match kind {
            "Deployment" => Some(&mut self.deployments.table),
            "StatefulSet" => Some(&mut self.statefulsets.table),
            "DaemonSet" => Some(&mut self.daemonsets.table),
            "ReplicaSet" => Some(&mut self.replicasets.table),
            "Pod" => Some(&mut self.pods.table),
            "CronJob" => Some(&mut self.cronjobs.table),
            "Job" => Some(&mut self.jobs.table),
            "Service" => Some(&mut self.services.table),
            "Ingress" => Some(&mut self.ingresses.table),
            "ConfigMap" => Some(&mut self.configmaps.table),
            "Secret" => Some(&mut self.secrets.table),
            "NetworkPolicy" => Some(&mut self.network_policies.table),
            "PodSecurity" => Some(&mut self.pod_security.table),
            "ResourceQuota" | "LimitRange" => Some(&mut self.resource_quotas.table),
            "AdmissionWebhook"
            | "ValidatingWebhookConfiguration"
            | "MutatingWebhookConfiguration" => Some(&mut self.list_views.admission_webhooks.table),
            "ServiceAccount" => Some(&mut self.list_views.service_accounts.table),
            "Role" => Some(&mut self.list_views.roles.table),
            "RoleBinding" => Some(&mut self.list_views.role_bindings.table),
            "ClusterRole" => Some(&mut self.list_views.cluster_roles.table),
            "ClusterRoleBinding" => Some(&mut self.list_views.cluster_role_bindings.table),
            "HorizontalPodAutoscaler" => Some(&mut self.list_views.hpas.table),
            "StorageClass" => Some(&mut self.list_views.storage_classes.table),
            "Namespace" => Some(&mut self.namespaces_view.table),
            "PersistentVolume" => Some(&mut self.persistent_volumes.table),
            "PersistentVolumeClaim" => Some(&mut self.persistent_volume_claims.table),
            "Node" => Some(&mut self.nodes.table),
            "Event" => Some(&mut self.events.table),
            _ => None,
        }
    }

    fn sync_pending_row(
        &mut self,
        kind: &str,
        namespace: &str,
        name: &str,
        key: &OptimisticResourceKey,
    ) {
        let row_key = Self::row_key_for_resource(kind, namespace, name);
        let pending_kind = self.optimistic.pending_kind_for(key);
        if let Some(table) = self.table_mut_for_kind(kind) {
            match pending_kind {
                Some(pending) => table.set_row_pending(row_key, pending),
                None => table.clear_row_pending(&row_key),
            }
        }
    }

    pub fn apply_optimistic_scale(
        &mut self,
        cluster_id: &str,
        kind: &str,
        namespace: &str,
        name: &str,
        desired: i32,
    ) {
        let key = OptimisticResourceKey::new(cluster_id, kind, namespace, name);
        if let Some(previous_desired) = self.set_scale_desired(kind, namespace, name, desired) {
            self.optimistic.begin_scale(key.clone(), previous_desired);
        } else {
            self.optimistic
                .begin_status_action(key.clone(), PendingMutationKind::Scale);
        }
        self.sync_pending_row(kind, namespace, name, &key);
    }

    pub fn apply_optimistic_image_update(
        &mut self,
        cluster_id: &str,
        kind: &str,
        namespace: &str,
        name: &str,
        container_name: &str,
        new_image: &str,
    ) {
        let key = OptimisticResourceKey::new(cluster_id, kind, namespace, name);
        if let Some((previous_images, previous_containers)) =
            self.set_container_image(kind, namespace, name, container_name, new_image)
        {
            self.optimistic
                .begin_update_image(key.clone(), previous_images, previous_containers);
        } else {
            self.optimistic
                .begin_status_action(key.clone(), PendingMutationKind::UpdateImage);
        }
        self.sync_pending_row(kind, namespace, name, &key);
    }

    pub fn apply_optimistic_status_action(
        &mut self,
        cluster_id: &str,
        kind: &str,
        namespace: &str,
        name: &str,
        action: PendingMutationKind,
    ) {
        let key = OptimisticResourceKey::new(cluster_id, kind, namespace, name);
        self.optimistic.begin_status_action(key.clone(), action);
        self.sync_pending_row(kind, namespace, name, &key);
    }

    pub fn confirm_optimistic_mutation(
        &mut self,
        cluster_id: &str,
        kind: &str,
        namespace: &str,
        name: &str,
        mutation_kind: PendingMutationKind,
    ) {
        let key = OptimisticResourceKey::new(cluster_id, kind, namespace, name);
        if self.optimistic.confirm(&key, mutation_kind).is_some() {
            self.sync_pending_row(kind, namespace, name, &key);
        }
    }

    pub fn rollback_optimistic_mutation(
        &mut self,
        cluster_id: &str,
        kind: &str,
        namespace: &str,
        name: &str,
        mutation_kind: PendingMutationKind,
    ) {
        let key = OptimisticResourceKey::new(cluster_id, kind, namespace, name);
        let Some(entry) = self.optimistic.rollback(&key, mutation_kind) else {
            return;
        };
        self.sync_pending_row(kind, namespace, name, &key);
        match entry.snapshot {
            OptimisticSnapshot::Scale { previous_desired } => {
                self.set_scale_desired(kind, namespace, name, previous_desired);
            }
            OptimisticSnapshot::UpdateImage {
                previous_images,
                previous_containers,
            } => {
                self.restore_images_and_containers(
                    kind,
                    namespace,
                    name,
                    previous_images,
                    previous_containers,
                );
            }
            OptimisticSnapshot::StatusOnly => {}
        }
    }

    fn set_scale_desired(
        &mut self,
        kind: &str,
        namespace: &str,
        name: &str,
        desired: i32,
    ) -> Option<i32> {
        let row_key = namespaced_key(namespace, name);
        match kind {
            "Deployment" => Self::update_list_item(
                &mut self.deployments.deployments,
                &self.deployments.key_index,
                &mut self.deployments.data_revision,
                &self.deployments.row_cache,
                &row_key,
                |d| d.namespace == namespace && d.name == name,
                |item| {
                    let prev = item.replicas.desired;
                    item.replicas.desired = desired;
                    prev
                },
            ),
            "StatefulSet" => Self::update_list_item(
                &mut self.statefulsets.statefulsets,
                &self.statefulsets.key_index,
                &mut self.statefulsets.data_revision,
                &self.statefulsets.row_cache,
                &row_key,
                |s| s.namespace == namespace && s.name == name,
                |item| {
                    let prev = item.replicas.desired;
                    item.replicas.desired = desired;
                    prev
                },
            ),
            "ReplicaSet" => Self::update_list_item(
                &mut self.replicasets.replicasets,
                &self.replicasets.key_index,
                &mut self.replicasets.data_revision,
                &self.replicasets.row_cache,
                &row_key,
                |r| r.namespace == namespace && r.name == name,
                |item| {
                    let prev = item.replicas.desired;
                    item.replicas.desired = desired;
                    prev
                },
            ),
            _ => None,
        }
    }

    fn set_container_image(
        &mut self,
        kind: &str,
        namespace: &str,
        name: &str,
        container_name: &str,
        new_image: &str,
    ) -> Option<(
        Vec<String>,
        Vec<orbit_core::kubernetes::models::ContainerImageInfo>,
    )> {
        self.mutate_workload_images(kind, namespace, name, |images, containers| {
            let prev_images = images.clone();
            let prev_containers = containers.clone();
            let target_idx = containers
                .iter()
                .position(|c| c.name == container_name)
                .or_else(|| (container_name.is_empty() && containers.len() == 1).then_some(0));
            if let Some(idx) = target_idx {
                containers[idx].image = new_image.to_string();
                *images = containers.iter().map(|c| c.image.clone()).collect();
            } else if !images.is_empty() {
                images[0] = new_image.to_string();
            }
            (prev_images, prev_containers)
        })
    }

    fn restore_images_and_containers(
        &mut self,
        kind: &str,
        namespace: &str,
        name: &str,
        previous_images: Vec<String>,
        previous_containers: Vec<orbit_core::kubernetes::models::ContainerImageInfo>,
    ) {
        self.mutate_workload_images(kind, namespace, name, move |images, containers| {
            *images = previous_images;
            *containers = previous_containers;
        });
    }

    fn mutate_workload_images<R>(
        &mut self,
        kind: &str,
        namespace: &str,
        name: &str,
        mutate: impl FnOnce(
            &mut Vec<String>,
            &mut Vec<orbit_core::kubernetes::models::ContainerImageInfo>,
        ) -> R,
    ) -> Option<R> {
        let row_key = namespaced_key(namespace, name);
        match kind {
            "Deployment" => Self::update_list_item(
                &mut self.deployments.deployments,
                &self.deployments.key_index,
                &mut self.deployments.data_revision,
                &self.deployments.row_cache,
                &row_key,
                |d| d.namespace == namespace && d.name == name,
                |item| mutate(&mut item.images, &mut item.containers),
            ),
            "StatefulSet" => Self::update_list_item(
                &mut self.statefulsets.statefulsets,
                &self.statefulsets.key_index,
                &mut self.statefulsets.data_revision,
                &self.statefulsets.row_cache,
                &row_key,
                |s| s.namespace == namespace && s.name == name,
                |item| mutate(&mut item.images, &mut item.containers),
            ),
            "DaemonSet" => Self::update_list_item(
                &mut self.daemonsets.daemonsets,
                &self.daemonsets.key_index,
                &mut self.daemonsets.data_revision,
                &self.daemonsets.row_cache,
                &row_key,
                |d| d.namespace == namespace && d.name == name,
                |item| mutate(&mut item.images, &mut item.containers),
            ),
            _ => None,
        }
    }

    fn update_list_item<T, R>(
        items: &mut [T],
        key_index: &KeyIndex,
        data_revision: &mut u64,
        row_cache: &FilteredRowsCache<T>,
        row_key: &str,
        fallback_match: impl Fn(&T) -> bool,
        update: impl FnOnce(&mut T) -> R,
    ) -> Option<R> {
        let idx = key_index
            .get(row_key)
            .or_else(|| items.iter().position(fallback_match))?;
        let item = items.get_mut(idx)?;
        let result = update(item);
        *data_revision = data_revision.wrapping_add(1);
        row_cache.clear();
        Some(result)
    }
}
