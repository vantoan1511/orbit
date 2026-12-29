use crate::components::data_table::DataTableState;
use crate::navigation::WorkspaceView;
use orbit_core::kubernetes::models::{
    ClusterRoleBindingInfo, ClusterRoleInfo, ConfigMapInfo, CronJobInfo, DaemonSetInfo,
    DeploymentInfo, HpaInfo, IngressInfo, JobInfo, NodeInfo, PersistentVolumeClaimInfo,
    PersistentVolumeInfo, PodInfo, PodMetricItem, PolicyInfo, ReplicaSetInfo, RoleBindingInfo,
    RoleInfo, SecretInfo, ServiceAccountInfo, StatefulSetInfo, StorageClassInfo,
};
use orbit_core::kubernetes::watchers::WatchUpdate;

use super::*;

/// Defines a cluster-scoped, generation-guarded list state machine.
/// Namespace filtering is applied client-side by the views (see `NamespaceFilterState`).
macro_rules! cluster_list_state {
    (@methods $state:ident, $status:ident, $field:ident, $item:ty, $cmd:ident, $row_key:expr $(, extra_cache: $extra_cache:ident)*) => {
        pub fn begin_load_for_cluster(&mut self, cluster_id: &str) -> ClusterBridgeCommand {
            let switching_cluster = self.cluster_id.as_deref() != Some(cluster_id);
            self.generation += 1;
            self.cluster_id = Some(cluster_id.to_string());
            self.status = $status::Loading;
            self.error_message = None;
            if switching_cluster {
                self.$field.clear();
                self.key_index.clear();
                self.row_cache.clear();
                $(self.$extra_cache.clear();)*
                self.data_revision = self.data_revision.wrapping_add(1);
                self.table.selected_row_key = None;
                self.table.clear_checked_rows();
                self.table.clear_all_pending_rows();
            }
            self.table.loading = self.$field.is_empty();
            self.table.refreshing = !self.$field.is_empty();
            ClusterBridgeCommand::$cmd {
                cluster_id: cluster_id.to_string(),
                generation: self.generation,
            }
        }

        pub fn begin_refresh(&mut self) -> Option<ClusterBridgeCommand> {
            let cluster_id = self.cluster_id.clone()?;
            self.generation += 1;
            self.status = $status::Loading;
            self.error_message = None;
            self.table.loading = self.$field.is_empty();
            self.table.refreshing = !self.$field.is_empty();
            Some(ClusterBridgeCommand::$cmd {
                cluster_id,
                generation: self.generation,
            })
        }

        pub fn reset_for_cluster(&mut self, cluster_id: &str) {
            self.generation += 1;
            self.cluster_id = Some(cluster_id.to_string());
            self.clear_to_idle();
        }

        pub fn reset_for_disconnected(&mut self) {
            self.generation += 1;
            self.watch_generation = self.watch_generation.wrapping_add(1);
            self.cluster_id = None;
            self.clear_to_idle();
        }

        fn clear_to_idle(&mut self) {
            self.status = $status::Idle;
            self.$field.clear();
            self.key_index.clear();
            self.row_cache.clear();
            $(self.$extra_cache.clear();)*
            self.data_revision = self.data_revision.wrapping_add(1);
            self.error_message = None;
            self.table.selected_row_key = None;
            self.table.clear_checked_rows();
            self.table.clear_all_pending_rows();
            self.table.loading = false;
            self.table.refreshing = false;
        }

        pub fn apply_loaded(
            &mut self,
            cluster_id: &str,
            generation: u64,
            items: Vec<$item>,
        ) -> bool {
            if self.cluster_id.as_deref() == Some(cluster_id) && self.generation == generation {
                self.status = $status::Loaded;
                self.$field = items;
                self.key_index.rebuild(&self.$field);
                self.table
                    .reconcile_checked_rows(self.$field.iter().map($row_key));
                self.row_cache.clear();
                $(self.$extra_cache.clear();)*
                self.data_revision = self.data_revision.wrapping_add(1);
                self.error_message = None;
                self.table.loading = false;
                self.table.refreshing = false;
                true
            } else {
                false
            }
        }

        pub fn apply_watch_update(
            &mut self,
            cluster_id: &str,
            watch_generation: u64,
            update: WatchUpdate<$item>,
        ) -> bool {
            if self.cluster_id.as_deref() != Some(cluster_id)
                || self.watch_generation != watch_generation
            {
                return false;
            }
            let mutated = apply_indexed_watch_update(
                &mut self.$field,
                &mut self.key_index,
                &mut self.data_revision,
                update,
                |_, _| {},
            );
            if mutated {
                self.table
                    .reconcile_checked_rows(self.$field.iter().map($row_key));
            }
            self.status = $status::Loaded;
            self.error_message = None;
            self.table.loading = false;
            self.table.refreshing = false;
            mutated
        }

        pub fn apply_watch_update_prefixed(
            &mut self,
            cluster_id: &str,
            watch_generation: u64,
            prefix: &str,
            update: WatchUpdate<$item>,
        ) -> bool {
            if self.cluster_id.as_deref() != Some(cluster_id)
                || self.watch_generation != watch_generation
            {
                return false;
            }
            let mutated = apply_indexed_watch_update_prefixed(
                &mut self.$field,
                &mut self.key_index,
                &mut self.data_revision,
                prefix,
                update,
            );
            if mutated {
                self.table
                    .reconcile_checked_rows(self.$field.iter().map($row_key));
            }
            self.status = $status::Loaded;
            self.error_message = None;
            self.table.loading = false;
            self.table.refreshing = false;
            mutated
        }

        pub fn apply_failed(
            &mut self,
            cluster_id: &str,
            generation: u64,
            message: String,
        ) -> bool {
            if self.cluster_id.as_deref() == Some(cluster_id) && self.generation == generation {
                self.status = $status::Error;
                self.error_message = Some(message);
                self.table.loading = false;
                self.table.refreshing = false;
                true
            } else {
                false
            }
        }

        pub fn needs_load_for_cluster(&self, cluster_id: &str) -> bool {
            self.cluster_id.as_deref() != Some(cluster_id) || self.status == $status::Idle
        }
    };
    ($state:ident, $status:ident, $field:ident, $item:ty, $cmd:ident) => {
        cluster_list_state!(
            $state,
            $status,
            $field,
            $item,
            $cmd,
            IndexedResourceKey::indexed_key
        );
    };
    ($state:ident, $status:ident, $field:ident, $item:ty, $cmd:ident, $row_key:expr) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
        pub enum $status {
            #[default]
            Idle,
            Loading,
            Loaded,
            Error,
        }

        #[derive(Debug, Clone, Default)]
        pub struct $state {
            pub cluster_id: Option<String>,
            pub generation: u64,
            pub watch_generation: u64,
            pub data_revision: u64,
            pub status: $status,
            pub $field: Vec<$item>,
            pub key_index: KeyIndex,
            pub row_cache: FilteredRowsCache<$item>,
            pub error_message: Option<String>,
            pub table: DataTableState,
        }

        impl $state {
            cluster_list_state!(@methods $state, $status, $field, $item, $cmd, $row_key);
        }
    };
    (paginated: $table_id:literal, $state:ident, $status:ident, $field:ident, $item:ty, $cmd:ident $(, formatted_cache: $formatted_field:ident : $formatted_ty:ty)?) => {
        cluster_list_state!(
            paginated: $table_id,
            $state,
            $status,
            $field,
            $item,
            $cmd,
            IndexedResourceKey::indexed_key
            $(, formatted_cache: $formatted_field : $formatted_ty)?
        );
    };
    (paginated: $table_id:literal, $state:ident, $status:ident, $field:ident, $item:ty, $cmd:ident, $row_key:expr $(, formatted_cache: $formatted_field:ident : $formatted_ty:ty)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
        pub enum $status {
            #[default]
            Idle,
            Loading,
            Loaded,
            Error,
        }

        #[derive(Debug, Clone)]
        pub struct $state {
            pub cluster_id: Option<String>,
            pub generation: u64,
            pub watch_generation: u64,
            pub data_revision: u64,
            pub status: $status,
            pub $field: Vec<$item>,
            pub key_index: KeyIndex,
            pub row_cache: FilteredRowsCache<$item>,
            $(pub $formatted_field: FilteredRowsCache<$formatted_ty>,)?
            pub error_message: Option<String>,
            pub table: DataTableState,
        }

        impl Default for $state {
            fn default() -> Self {
                Self::new()
            }
        }

        impl $state {
            pub fn new() -> Self {
                Self {
                    cluster_id: None,
                    generation: 0,
                    watch_generation: 0,
                    data_revision: 0,
                    status: $status::Idle,
                    $field: Vec::new(),
                    key_index: KeyIndex::default(),
                    row_cache: FilteredRowsCache::default(),
                    $($formatted_field: FilteredRowsCache::default(),)?
                    error_message: None,
                    table: DataTableState::new().with_pagination(),
                }
            }

            pub fn hydrate_table_preferences(
                &mut self,
                cluster_id: Option<&str>,
                prefs: &orbit_core::config::PersistedTablePreferences,
                columns: &[crate::components::TableColumn],
            ) {
                self.table
                    .hydrate_from_preferences($table_id, cluster_id, prefs, columns);
            }

            cluster_list_state!(
                @methods $state,
                $status,
                $field,
                $item,
                $cmd,
                $row_key
                $(, extra_cache: $formatted_field)?
            );
        }
    };
}

cluster_list_state!(
    paginated: "deployments",
    DeploymentsState,
    DeploymentsLoadStatus,
    deployments,
    DeploymentInfo,
    LoadDeployments
);
cluster_list_state!(
    paginated: "statefulsets",
    StatefulSetsState,
    StatefulSetsLoadStatus,
    statefulsets,
    StatefulSetInfo,
    LoadStatefulSets
);
cluster_list_state!(
    paginated: "replicasets",
    ReplicaSetsState,
    ReplicaSetsLoadStatus,
    replicasets,
    ReplicaSetInfo,
    LoadReplicaSets
);
cluster_list_state!(
    paginated: "daemonsets",
    DaemonSetsState,
    DaemonSetsLoadStatus,
    daemonsets,
    DaemonSetInfo,
    LoadDaemonSets
);
cluster_list_state!(
    paginated: "jobs",
    JobsState,
    JobsLoadStatus,
    jobs,
    JobInfo,
    LoadJobs
);
cluster_list_state!(
    paginated: "cronjobs",
    CronJobsState,
    CronJobsLoadStatus,
    cronjobs,
    CronJobInfo,
    LoadCronJobs
);
cluster_list_state!(
    paginated: "pods",
    PodsState,
    PodsLoadStatus,
    pods,
    PodInfo,
    LoadPods,
    formatted_cache: formatted_row_cache: crate::views::pods::FormattedPodRow
);

impl PodsState {
    /// Applies a live Pod watch update while preserving existing CPU/memory metrics
    /// (which arrive asynchronously from the PodMetrics poller).
    pub fn apply_pod_watch_update(
        &mut self,
        cluster_id: &str,
        watch_generation: u64,
        update: WatchUpdate<PodInfo>,
    ) -> bool {
        if self.cluster_id.as_deref() != Some(cluster_id)
            || self.watch_generation != watch_generation
        {
            return false;
        }
        let mutated = apply_indexed_watch_update(
            &mut self.pods,
            &mut self.key_index,
            &mut self.data_revision,
            update,
            |existing, incoming| {
                if incoming.cpu.is_none() {
                    incoming.cpu = existing.cpu.clone();
                    incoming.cpu_cores = existing.cpu_cores;
                    incoming.cpu_pct = existing.cpu_pct;
                }
                if incoming.memory.is_none() {
                    incoming.memory = existing.memory.clone();
                    incoming.memory_bytes = existing.memory_bytes;
                    incoming.memory_pct = existing.memory_pct;
                }
            },
        );
        if mutated {
            self.table
                .reconcile_checked_rows(self.pods.iter().map(IndexedResourceKey::indexed_key));
        }
        self.status = PodsLoadStatus::Loaded;
        self.error_message = None;
        self.table.loading = false;
        self.table.refreshing = false;
        mutated
    }

    /// Merges a polled `PodMetrics` batch into existing pods in O(M) via `key_index`.
    pub fn apply_pod_metrics_batch(
        &mut self,
        cluster_id: &str,
        watch_generation: u64,
        metrics: &[PodMetricItem],
    ) -> bool {
        if self.cluster_id.as_deref() != Some(cluster_id)
            || self.watch_generation != watch_generation
            || metrics.is_empty()
        {
            return false;
        }
        let mut mutated = false;
        for metric in metrics {
            let key = if metric.namespace.is_empty() {
                metric.name.clone()
            } else {
                format!("{}/{}", metric.namespace, metric.name)
            };
            if let Some(idx) = self.key_index.get(&key) {
                let pod = &mut self.pods[idx];
                let changed = pod.cpu.as_deref() != Some(metric.cpu.as_str())
                    || pod.memory.as_deref() != Some(metric.memory.as_str())
                    || pod.cpu_cores != metric.cpu_cores
                    || pod.memory_bytes != metric.memory_bytes;
                if changed {
                    pod.cpu = Some(metric.cpu.clone());
                    pod.memory = Some(metric.memory.clone());
                    pod.cpu_cores = metric.cpu_cores;
                    pod.memory_bytes = metric.memory_bytes;
                    mutated = true;
                }
            }
        }
        if mutated {
            self.data_revision = self.data_revision.wrapping_add(1);
        }
        mutated
    }
}

cluster_list_state!(
    paginated: "ingresses",
    IngressesState,
    IngressesLoadStatus,
    ingresses,
    IngressInfo,
    LoadIngresses
);
cluster_list_state!(
    paginated: "configmaps",
    ConfigMapsState,
    ConfigMapsLoadStatus,
    configmaps,
    ConfigMapInfo,
    LoadConfigMaps
);
cluster_list_state!(
    paginated: "secrets",
    SecretsState,
    SecretsLoadStatus,
    secrets,
    SecretInfo,
    LoadSecrets
);
cluster_list_state!(
    paginated: "persistent_volumes",
    PersistentVolumesState,
    PersistentVolumesLoadStatus,
    persistent_volumes,
    PersistentVolumeInfo,
    LoadPersistentVolumes
);
cluster_list_state!(
    paginated: "persistent_volume_claims",
    PersistentVolumeClaimsState,
    PersistentVolumeClaimsLoadStatus,
    persistent_volume_claims,
    PersistentVolumeClaimInfo,
    LoadPersistentVolumeClaims
);
cluster_list_state!(
    paginated: "network_policies",
    NetworkPoliciesState,
    NetworkPoliciesLoadStatus,
    network_policies,
    PolicyInfo,
    LoadNetworkPolicies,
    |policy: &PolicyInfo| format!("{}/{}", policy.namespace, policy.name)
);
cluster_list_state!(
    paginated: "pod_security",
    PodSecurityState,
    PodSecurityLoadStatus,
    policies,
    PolicyInfo,
    LoadPodSecurity,
    |policy: &PolicyInfo| format!("{}/{}", policy.namespace, policy.name)
);
cluster_list_state!(
    paginated: "hpas",
    HpasState,
    HpasLoadStatus,
    hpas,
    HpaInfo,
    LoadHpas
);
cluster_list_state!(
    paginated: "storage_classes",
    StorageClassesState,
    StorageClassesLoadStatus,
    classes,
    StorageClassInfo,
    LoadStorageClasses
);
cluster_list_state!(
    paginated: "security_overview",
    SecurityOverviewState,
    SecurityOverviewLoadStatus,
    policies,
    PolicyInfo,
    LoadSecurityOverview,
    |policy: &PolicyInfo| format!("{}/{}/{}", policy.kind, policy.namespace, policy.name)
);
cluster_list_state!(
    paginated: "admission_webhooks",
    AdmissionWebhooksState,
    AdmissionWebhooksLoadStatus,
    policies,
    PolicyInfo,
    LoadAdmissionWebhooks,
    |policy: &PolicyInfo| format!("{}/{}", policy.kind, policy.name)
);
cluster_list_state!(
    paginated: "service_accounts",
    ServiceAccountsState,
    ServiceAccountsLoadStatus,
    service_accounts,
    ServiceAccountInfo,
    LoadServiceAccounts
);
cluster_list_state!(
    paginated: "roles",
    RolesState,
    RolesLoadStatus,
    roles,
    RoleInfo,
    LoadRoles
);
cluster_list_state!(
    paginated: "role_bindings",
    RoleBindingsState,
    RoleBindingsLoadStatus,
    role_bindings,
    RoleBindingInfo,
    LoadRoleBindings
);
cluster_list_state!(
    paginated: "cluster_roles",
    ClusterRolesState,
    ClusterRolesLoadStatus,
    cluster_roles,
    ClusterRoleInfo,
    LoadClusterRoles
);
cluster_list_state!(
    paginated: "cluster_role_bindings",
    ClusterRoleBindingsState,
    ClusterRoleBindingsLoadStatus,
    cluster_role_bindings,
    ClusterRoleBindingInfo,
    LoadClusterRoleBindings
);

/// Read-only list views that share the same cluster-scoped load lifecycle
/// (HPAs, StorageClasses, Security Overview, Admission Webhooks, RBAC).
#[derive(Debug, Clone, Default)]
pub struct ClusterListViews {
    pub hpas: HpasState,
    pub storage_classes: StorageClassesState,
    pub security_overview: SecurityOverviewState,
    pub admission_webhooks: AdmissionWebhooksState,
    pub service_accounts: ServiceAccountsState,
    pub roles: RolesState,
    pub role_bindings: RoleBindingsState,
    pub cluster_roles: ClusterRolesState,
    pub cluster_role_bindings: ClusterRoleBindingsState,
}

impl ClusterListViews {
    /// Returns the load command when `view` is one of these views and its data is stale.
    pub fn load_command(
        &mut self,
        view: WorkspaceView,
        cluster_id: &str,
    ) -> Option<ClusterBridgeCommand> {
        match view {
            WorkspaceView::Hpas if self.hpas.needs_load_for_cluster(cluster_id) => {
                Some(self.hpas.begin_load_for_cluster(cluster_id))
            }
            WorkspaceView::StorageClasses
                if self.storage_classes.needs_load_for_cluster(cluster_id) =>
            {
                Some(self.storage_classes.begin_load_for_cluster(cluster_id))
            }
            WorkspaceView::SecurityOverview
                if self.security_overview.needs_load_for_cluster(cluster_id) =>
            {
                Some(self.security_overview.begin_load_for_cluster(cluster_id))
            }
            WorkspaceView::AdmissionWebhooks
                if self.admission_webhooks.needs_load_for_cluster(cluster_id) =>
            {
                Some(self.admission_webhooks.begin_load_for_cluster(cluster_id))
            }
            WorkspaceView::ServiceAccounts
                if self.service_accounts.needs_load_for_cluster(cluster_id) =>
            {
                Some(self.service_accounts.begin_load_for_cluster(cluster_id))
            }
            WorkspaceView::Roles if self.roles.needs_load_for_cluster(cluster_id) => {
                Some(self.roles.begin_load_for_cluster(cluster_id))
            }
            WorkspaceView::RoleBindings
                if self.role_bindings.needs_load_for_cluster(cluster_id) =>
            {
                Some(self.role_bindings.begin_load_for_cluster(cluster_id))
            }
            WorkspaceView::ClusterRoles
                if self.cluster_roles.needs_load_for_cluster(cluster_id) =>
            {
                Some(self.cluster_roles.begin_load_for_cluster(cluster_id))
            }
            WorkspaceView::ClusterRoleBindings
                if self.cluster_role_bindings.needs_load_for_cluster(cluster_id) =>
            {
                Some(self.cluster_role_bindings.begin_load_for_cluster(cluster_id))
            }
            _ => None,
        }
    }

    /// Loads the active view and resets the others when a cluster connects.
    pub fn on_cluster_connected(
        &mut self,
        active_view: WorkspaceView,
        cluster_id: &str,
        commands: &mut Vec<ClusterBridgeCommand>,
    ) {
        macro_rules! connect {
            ($state:expr, $view:expr) => {
                if active_view == $view {
                    commands.push($state.begin_load_for_cluster(cluster_id));
                } else {
                    $state.reset_for_cluster(cluster_id);
                }
            };
        }
        connect!(self.hpas, WorkspaceView::Hpas);
        connect!(self.storage_classes, WorkspaceView::StorageClasses);
        connect!(self.security_overview, WorkspaceView::SecurityOverview);
        connect!(self.admission_webhooks, WorkspaceView::AdmissionWebhooks);
        connect!(self.service_accounts, WorkspaceView::ServiceAccounts);
        connect!(self.roles, WorkspaceView::Roles);
        connect!(self.role_bindings, WorkspaceView::RoleBindings);
        connect!(self.cluster_roles, WorkspaceView::ClusterRoles);
        connect!(self.cluster_role_bindings, WorkspaceView::ClusterRoleBindings);
    }

    pub fn reset_for_disconnected(&mut self) {
        self.hpas.reset_for_disconnected();
        self.storage_classes.reset_for_disconnected();
        self.security_overview.reset_for_disconnected();
        self.admission_webhooks.reset_for_disconnected();
        self.service_accounts.reset_for_disconnected();
        self.roles.reset_for_disconnected();
        self.role_bindings.reset_for_disconnected();
        self.cluster_roles.reset_for_disconnected();
        self.cluster_role_bindings.reset_for_disconnected();
    }

    /// Refresh commands for views that are active or already loaded for this cluster.
    pub fn refresh_commands(
        &mut self,
        active_view: WorkspaceView,
        cluster_id: &str,
    ) -> Vec<ClusterBridgeCommand> {
        let mut commands = Vec::new();
        macro_rules! refresh {
            ($state:expr, $view:expr) => {
                if active_view == $view || $state.cluster_id.is_some() {
                    commands.push(
                        $state
                            .begin_refresh()
                            .unwrap_or_else(|| $state.begin_load_for_cluster(cluster_id)),
                    );
                }
            };
        }
        refresh!(self.hpas, WorkspaceView::Hpas);
        refresh!(self.storage_classes, WorkspaceView::StorageClasses);
        refresh!(self.security_overview, WorkspaceView::SecurityOverview);
        refresh!(self.admission_webhooks, WorkspaceView::AdmissionWebhooks);
        refresh!(self.service_accounts, WorkspaceView::ServiceAccounts);
        refresh!(self.roles, WorkspaceView::Roles);
        refresh!(self.role_bindings, WorkspaceView::RoleBindings);
        refresh!(self.cluster_roles, WorkspaceView::ClusterRoles);
        refresh!(self.cluster_role_bindings, WorkspaceView::ClusterRoleBindings);
        commands
    }

    /// Applies a bridge event. Returns `true` when the event belonged to one of these views.
    pub fn apply_event(&mut self, event: &ClusterBridgeEvent) -> bool {
        match event {
            ClusterBridgeEvent::HpasLoaded {
                cluster_id,
                generation,
                hpas,
            } => {
                self.hpas
                    .apply_loaded(cluster_id, *generation, hpas.clone());
            }
            ClusterBridgeEvent::HpasLoadFailed {
                cluster_id,
                generation,
                message,
            } => {
                self.hpas
                    .apply_failed(cluster_id, *generation, message.clone());
            }
            ClusterBridgeEvent::StorageClassesLoaded {
                cluster_id,
                generation,
                classes,
            } => {
                self.storage_classes
                    .apply_loaded(cluster_id, *generation, classes.clone());
            }
            ClusterBridgeEvent::StorageClassesLoadFailed {
                cluster_id,
                generation,
                message,
            } => {
                self.storage_classes
                    .apply_failed(cluster_id, *generation, message.clone());
            }
            ClusterBridgeEvent::SecurityOverviewLoaded {
                cluster_id,
                generation,
                policies,
            } => {
                self.security_overview
                    .apply_loaded(cluster_id, *generation, policies.clone());
            }
            ClusterBridgeEvent::SecurityOverviewLoadFailed {
                cluster_id,
                generation,
                message,
            } => {
                self.security_overview
                    .apply_failed(cluster_id, *generation, message.clone());
            }
            ClusterBridgeEvent::AdmissionWebhooksLoaded {
                cluster_id,
                generation,
                policies,
            } => {
                self.admission_webhooks
                    .apply_loaded(cluster_id, *generation, policies.clone());
            }
            ClusterBridgeEvent::AdmissionWebhooksLoadFailed {
                cluster_id,
                generation,
                message,
            } => {
                self.admission_webhooks
                    .apply_failed(cluster_id, *generation, message.clone());
            }
            ClusterBridgeEvent::ServiceAccountsLoaded {
                cluster_id,
                generation,
                service_accounts,
            } => {
                self.service_accounts
                    .apply_loaded(cluster_id, *generation, service_accounts.clone());
            }
            ClusterBridgeEvent::ServiceAccountsLoadFailed {
                cluster_id,
                generation,
                message,
            } => {
                self.service_accounts
                    .apply_failed(cluster_id, *generation, message.clone());
            }
            ClusterBridgeEvent::RolesLoaded {
                cluster_id,
                generation,
                roles,
            } => {
                self.roles
                    .apply_loaded(cluster_id, *generation, roles.clone());
            }
            ClusterBridgeEvent::RolesLoadFailed {
                cluster_id,
                generation,
                message,
            } => {
                self.roles
                    .apply_failed(cluster_id, *generation, message.clone());
            }
            ClusterBridgeEvent::RoleBindingsLoaded {
                cluster_id,
                generation,
                role_bindings,
            } => {
                self.role_bindings
                    .apply_loaded(cluster_id, *generation, role_bindings.clone());
            }
            ClusterBridgeEvent::RoleBindingsLoadFailed {
                cluster_id,
                generation,
                message,
            } => {
                self.role_bindings
                    .apply_failed(cluster_id, *generation, message.clone());
            }
            ClusterBridgeEvent::ClusterRolesLoaded {
                cluster_id,
                generation,
                cluster_roles,
            } => {
                self.cluster_roles
                    .apply_loaded(cluster_id, *generation, cluster_roles.clone());
            }
            ClusterBridgeEvent::ClusterRolesLoadFailed {
                cluster_id,
                generation,
                message,
            } => {
                self.cluster_roles
                    .apply_failed(cluster_id, *generation, message.clone());
            }
            ClusterBridgeEvent::ClusterRoleBindingsLoaded {
                cluster_id,
                generation,
                cluster_role_bindings,
            } => {
                self.cluster_role_bindings
                    .apply_loaded(cluster_id, *generation, cluster_role_bindings.clone());
            }
            ClusterBridgeEvent::ClusterRoleBindingsLoadFailed {
                cluster_id,
                generation,
                message,
            } => {
                self.cluster_role_bindings
                    .apply_failed(cluster_id, *generation, message.clone());
            }
            _ => return false,
        }
        true
    }
}

cluster_list_state!(
    paginated: "nodes",
    NodesState,
    NodesLoadStatus,
    nodes,
    NodeInfo,
    LoadNodes
);
