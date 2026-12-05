use std::collections::{HashMap, HashSet};

use gpui::ScrollHandle;
use orbit_core::config::{OrbitConfig, SelectedNamespacesByViewMap};
use orbit_core::kubernetes::kubeconfig_import::AddClusterRequest;
use orbit_core::kubernetes::logs::WorkloadPodTarget;
use orbit_core::kubernetes::manager::ClusterSwitchOutcome;
use orbit_core::kubernetes::models::{
    ClusterInfo, ConfigMapInfo, CronJobInfo, DaemonSetInfo, DeploymentInfo, EventInfo, HpaInfo,
    IngressInfo, JobInfo, NamespaceInfo, NodeInfo, PersistentVolumeClaimInfo, PersistentVolumeInfo,
    PodInfo, PodMetricItem, PolicyInfo, ReplicaSetInfo, SecretInfo, ServiceInfo, StatefulSetInfo,
    StorageClassInfo, UserProfileInfo,
};
use orbit_core::kubernetes::overview::ClusterOverviewSummary;
use orbit_core::kubernetes::port_forward::PersistedPortForward;
use orbit_core::kubernetes::services::ServiceEndpointsSnapshot;
use orbit_core::kubernetes::storage_overview::StorageOverviewSnapshot;
use orbit_core::kubernetes::watchers::{WatchAction, WatchUpdate};
use orbit_core::kubernetes::workloads_overview::WorkloadsOverviewSnapshot;

pub use crate::add_cluster_state::*;
use crate::components::data_table::DataTableState;
use crate::navigation::{EditTabTarget, LogsTabTarget, SidebarCategory, WorkspaceTab, WorkspaceView};
pub use crate::watch_state::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClusterConnectionState {
    Disconnected,
    Connecting {
        cluster_id: String,
        display_name: String,
    },
    Connected {
        cluster_id: String,
        display_name: String,
        k8s_version: Option<String>,
    },
    Unreachable {
        cluster_id: String,
        display_name: String,
        server_url: Option<String>,
        error_message: String,
    },
    Error {
        cluster_id: Option<String>,
        display_name: Option<String>,
        error_message: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum ClusterBridgeCommand {
    LoadContexts,
    SwitchCluster {
        cluster_id: String,
    },
    ReconnectActiveCluster,
    DisconnectCluster,
    RefreshClusters,
    LoadOverview {
        cluster_id: String,
        generation: u64,
    },
    LoadWorkloadsOverview {
        cluster_id: String,
        generation: u64,
    },
    LoadNamespaces {
        cluster_id: String,
        generation: u64,
    },
    LoadDeployments {
        cluster_id: String,
        generation: u64,
    },
    LoadStatefulSets {
        cluster_id: String,
        generation: u64,
    },
    LoadDaemonSets {
        cluster_id: String,
        generation: u64,
    },
    LoadReplicaSets {
        cluster_id: String,
        generation: u64,
    },
    LoadJobs {
        cluster_id: String,
        generation: u64,
    },
    LoadCronJobs {
        cluster_id: String,
        generation: u64,
    },
    LoadPods {
        cluster_id: String,
        generation: u64,
    },
    LoadServices {
        cluster_id: String,
        generation: u64,
    },
    LoadIngresses {
        cluster_id: String,
        generation: u64,
    },
    LoadConfigMaps {
        cluster_id: String,
        generation: u64,
    },
    LoadSecrets {
        cluster_id: String,
        generation: u64,
    },
    LoadPersistentVolumes {
        cluster_id: String,
        generation: u64,
    },
    LoadPersistentVolumeClaims {
        cluster_id: String,
        generation: u64,
    },
    LoadStorageOverview {
        cluster_id: String,
        generation: u64,
    },
    LoadNetworkPolicies {
        cluster_id: String,
        generation: u64,
    },
    LoadPodSecurity {
        cluster_id: String,
        generation: u64,
    },
    LoadResourceQuotas {
        cluster_id: String,
        generation: u64,
    },
    LoadHpas {
        cluster_id: String,
        generation: u64,
    },
    LoadStorageClasses {
        cluster_id: String,
        generation: u64,
    },
    LoadSecurityOverview {
        cluster_id: String,
        generation: u64,
    },
    LoadAdmissionWebhooks {
        cluster_id: String,
        generation: u64,
    },
    LoadNodes {
        cluster_id: String,
        generation: u64,
    },
    LoadEvents {
        cluster_id: String,
        generation: u64,
    },
    LoadResourceYaml {
        cluster_id: String,
        generation: u64,
        kind: String,
        namespace: Option<String>,
        name: String,
    },
    LoadResourceForEdit {
        cluster_id: String,
        request_id: u64,
        kind: String,
        namespace: Option<String>,
        name: String,
    },
    ApplyResource {
        cluster_id: String,
        request_id: u64,
        kind: String,
        namespace: Option<String>,
        name: String,
        raw_json: serde_json::Value,
    },
    CreateResource {
        cluster_id: String,
        request_id: u64,
        kind: String,
        namespace: Option<String>,
        raw_json: serde_json::Value,
    },
    SaveNamespaceSelection {
        cluster_id: String,
        view_id: String,
        namespaces: Vec<String>,
    },
    SaveWorkspaceTabs {
        cluster_id: String,
        open_tabs: Vec<String>,
        active_tab: Option<String>,
    },
    SaveTableConfig {
        table_id: String,
        config: orbit_core::config::PersistedTableConfig,
    },
    SaveClusterTableFilters {
        cluster_id: String,
        table_id: String,
        filters: orbit_core::config::PersistedClusterTableFilters,
    },
    SaveThemeMode {
        mode: String,
    },
    SaveEnableExperienceFeatures {
        enabled: bool,
    },
    AddCluster(AddClusterRequest),
    ScaleWorkload {
        cluster_id: String,
        namespace: String,
        kind: String,
        name: String,
        replicas: i32,
    },
    UpdateWorkloadImage {
        cluster_id: String,
        namespace: String,
        kind: String,
        name: String,
        container_name: String,
        image: String,
    },
    RestartWorkload {
        cluster_id: String,
        namespace: String,
        kind: String,
        name: String,
    },
    RestartPod {
        cluster_id: String,
        namespace: String,
        name: String,
    },
    TriggerCronJob {
        cluster_id: String,
        namespace: String,
        name: String,
    },
    DeleteResource {
        cluster_id: String,
        namespace: Option<String>,
        kind: String,
        name: String,
    },
    StartLogStream {
        cluster_id: String,
        stream_id: u64,
        namespace: String,
        workload_kind: String,
        workload_name: String,
        pod_filter: Option<String>,
        container_filter: Option<String>,
        tail_lines: i64,
        include_unavailable_pods: bool,
    },
    StopLogStream {
        stream_id: u64,
    },
    LoadPortForwards {
        cluster_id: String,
        generation: u64,
    },
    StartPortForward {
        cluster_id: String,
        namespace: String,
        kind: String,
        name: String,
        local_port: u16,
        remote_port: u16,
    },
    StopPortForward {
        cluster_id: String,
        id: String,
    },
    StopSelectedPortForwards {
        cluster_id: String,
        ids: Vec<String>,
    },
    StopAllPortForwards {
        cluster_id: String,
    },
    SyncActiveWatchers {
        cluster_id: String,
        generation: u64,
        kinds: Vec<WatchResourceKind>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkloadActionKind {
    Scale,
    UpdateImage,
    Restart,
    RestartPod,
    TriggerCronJob,
    Delete,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogLineChunk {
    pub pod: String,
    pub container: String,
    pub lines: Vec<String>,
}

#[derive(Debug, Clone)]
pub enum ClusterBridgeEvent {
    ContextsLoaded {
        clusters: Vec<ClusterInfo>,
        kubeconfig_error: Option<String>,
    },
    ClusterConnected {
        outcome: ClusterSwitchOutcome,
        clusters: Vec<ClusterInfo>,
        profile: UserProfileInfo,
    },
    ClusterUnreachable {
        outcome: ClusterSwitchOutcome,
        clusters: Vec<ClusterInfo>,
        profile: UserProfileInfo,
    },
    ConnectionError {
        cluster_id: Option<String>,
        message: String,
        clusters: Vec<ClusterInfo>,
    },
    ClusterDisconnected {
        previous_cluster_id: Option<String>,
        clusters: Vec<ClusterInfo>,
    },
    OverviewLoaded {
        cluster_id: String,
        generation: u64,
        summary: ClusterOverviewSummary,
    },
    OverviewLoadFailed {
        cluster_id: String,
        generation: u64,
        message: String,
    },
    WorkloadsOverviewLoaded {
        cluster_id: String,
        generation: u64,
        snapshot: WorkloadsOverviewSnapshot,
    },
    WorkloadsOverviewLoadFailed {
        cluster_id: String,
        generation: u64,
        message: String,
    },
    NamespacesLoaded {
        cluster_id: String,
        generation: u64,
        namespaces: Vec<NamespaceInfo>,
    },
    NamespacesLoadFailed {
        cluster_id: String,
        generation: u64,
        message: String,
    },
    DeploymentsLoaded {
        cluster_id: String,
        generation: u64,
        deployments: Vec<DeploymentInfo>,
    },
    DeploymentsLoadFailed {
        cluster_id: String,
        generation: u64,
        message: String,
    },
    StatefulSetsLoaded {
        cluster_id: String,
        generation: u64,
        statefulsets: Vec<StatefulSetInfo>,
    },
    StatefulSetsLoadFailed {
        cluster_id: String,
        generation: u64,
        message: String,
    },
    DaemonSetsLoaded {
        cluster_id: String,
        generation: u64,
        daemonsets: Vec<DaemonSetInfo>,
    },
    DaemonSetsLoadFailed {
        cluster_id: String,
        generation: u64,
        message: String,
    },
    ReplicaSetsLoaded {
        cluster_id: String,
        generation: u64,
        replicasets: Vec<ReplicaSetInfo>,
    },
    ReplicaSetsLoadFailed {
        cluster_id: String,
        generation: u64,
        message: String,
    },
    JobsLoaded {
        cluster_id: String,
        generation: u64,
        jobs: Vec<JobInfo>,
    },
    JobsLoadFailed {
        cluster_id: String,
        generation: u64,
        message: String,
    },
    CronJobsLoaded {
        cluster_id: String,
        generation: u64,
        cronjobs: Vec<CronJobInfo>,
    },
    CronJobsLoadFailed {
        cluster_id: String,
        generation: u64,
        message: String,
    },
    PodsLoaded {
        cluster_id: String,
        generation: u64,
        pods: Vec<PodInfo>,
    },
    PodsLoadFailed {
        cluster_id: String,
        generation: u64,
        message: String,
    },
    ServicesLoaded {
        cluster_id: String,
        generation: u64,
        services: Vec<ServiceInfo>,
    },
    ServicesLoadFailed {
        cluster_id: String,
        generation: u64,
        message: String,
    },
    IngressesLoaded {
        cluster_id: String,
        generation: u64,
        ingresses: Vec<IngressInfo>,
    },
    IngressesLoadFailed {
        cluster_id: String,
        generation: u64,
        message: String,
    },
    ConfigMapsLoaded {
        cluster_id: String,
        generation: u64,
        configmaps: Vec<ConfigMapInfo>,
    },
    ConfigMapsLoadFailed {
        cluster_id: String,
        generation: u64,
        message: String,
    },
    SecretsLoaded {
        cluster_id: String,
        generation: u64,
        secrets: Vec<SecretInfo>,
    },
    SecretsLoadFailed {
        cluster_id: String,
        generation: u64,
        message: String,
    },
    PersistentVolumesLoaded {
        cluster_id: String,
        generation: u64,
        persistent_volumes: Vec<PersistentVolumeInfo>,
    },
    PersistentVolumesLoadFailed {
        cluster_id: String,
        generation: u64,
        message: String,
    },
    PersistentVolumeClaimsLoaded {
        cluster_id: String,
        generation: u64,
        persistent_volume_claims: Vec<PersistentVolumeClaimInfo>,
    },
    PersistentVolumeClaimsLoadFailed {
        cluster_id: String,
        generation: u64,
        message: String,
    },
    StorageOverviewLoaded {
        cluster_id: String,
        generation: u64,
        snapshot: StorageOverviewSnapshot,
    },
    StorageOverviewLoadFailed {
        cluster_id: String,
        generation: u64,
        message: String,
    },
    NetworkPoliciesLoaded {
        cluster_id: String,
        generation: u64,
        network_policies: Vec<PolicyInfo>,
    },
    NetworkPoliciesLoadFailed {
        cluster_id: String,
        generation: u64,
        message: String,
    },
    PodSecurityLoaded {
        cluster_id: String,
        generation: u64,
        policies: Vec<PolicyInfo>,
    },
    PodSecurityLoadFailed {
        cluster_id: String,
        generation: u64,
        message: String,
    },
    HpasLoaded {
        cluster_id: String,
        generation: u64,
        hpas: Vec<HpaInfo>,
    },
    HpasLoadFailed {
        cluster_id: String,
        generation: u64,
        message: String,
    },
    StorageClassesLoaded {
        cluster_id: String,
        generation: u64,
        classes: Vec<StorageClassInfo>,
    },
    StorageClassesLoadFailed {
        cluster_id: String,
        generation: u64,
        message: String,
    },
    SecurityOverviewLoaded {
        cluster_id: String,
        generation: u64,
        policies: Vec<PolicyInfo>,
    },
    SecurityOverviewLoadFailed {
        cluster_id: String,
        generation: u64,
        message: String,
    },
    AdmissionWebhooksLoaded {
        cluster_id: String,
        generation: u64,
        policies: Vec<PolicyInfo>,
    },
    AdmissionWebhooksLoadFailed {
        cluster_id: String,
        generation: u64,
        message: String,
    },
    ResourceQuotasLoaded {
        cluster_id: String,
        generation: u64,
        policies: Vec<PolicyInfo>,
    },
    ResourceQuotasLoadFailed {
        cluster_id: String,
        generation: u64,
        message: String,
    },
    NodesLoaded {
        cluster_id: String,
        generation: u64,
        nodes: Vec<NodeInfo>,
    },
    NodesLoadFailed {
        cluster_id: String,
        generation: u64,
        message: String,
    },
    EventsLoaded {
        cluster_id: String,
        generation: u64,
        events: Vec<EventInfo>,
    },
    EventsLoadFailed {
        cluster_id: String,
        generation: u64,
        message: String,
    },
    ResourceYamlLoaded {
        cluster_id: String,
        generation: u64,
        kind: String,
        namespace: Option<String>,
        name: String,
        yaml: String,
    },
    ResourceYamlLoadFailed {
        cluster_id: String,
        generation: u64,
        kind: String,
        namespace: Option<String>,
        name: String,
        message: String,
    },
    ResourceForEditLoaded {
        cluster_id: String,
        request_id: u64,
        kind: String,
        namespace: Option<String>,
        name: String,
        raw_json: serde_json::Value,
        yaml: String,
    },
    ResourceForEditLoadFailed {
        cluster_id: String,
        request_id: u64,
        kind: String,
        namespace: Option<String>,
        name: String,
        message: String,
    },
    ResourceApplied {
        cluster_id: String,
        request_id: u64,
        kind: String,
        namespace: Option<String>,
        name: String,
        raw_json: serde_json::Value,
        yaml: String,
        message: String,
    },
    ResourceApplyFailed {
        cluster_id: String,
        request_id: u64,
        kind: String,
        namespace: Option<String>,
        name: String,
        message: String,
        is_conflict: bool,
    },
    ResourceCreated {
        cluster_id: String,
        request_id: u64,
        kind: String,
        namespace: Option<String>,
        name: String,
        raw_json: serde_json::Value,
        yaml: String,
        message: String,
    },
    ResourceCreateFailed {
        cluster_id: String,
        request_id: u64,
        kind: String,
        namespace: Option<String>,
        message: String,
    },
    SettingsSaveFailed {
        message: String,
    },
    ClusterAdded {
        added_contexts: Vec<String>,
        clusters: Vec<ClusterInfo>,
        switch_outcome: Option<ClusterSwitchOutcome>,
        profile: Option<UserProfileInfo>,
    },
    AddClusterFailed {
        message: String,
    },
    WorkloadActionSucceeded {
        cluster_id: String,
        action: WorkloadActionKind,
        kind: String,
        namespace: String,
        name: String,
        message: String,
    },
    WorkloadActionFailed {
        cluster_id: String,
        action: WorkloadActionKind,
        kind: String,
        namespace: String,
        name: String,
        message: String,
    },
    LogTargetsResolved {
        cluster_id: String,
        stream_id: u64,
        pods: Vec<WorkloadPodTarget>,
        active_pod_count: usize,
        excluded_unavailable_count: usize,
    },
    LogLinesReceived {
        cluster_id: String,
        stream_id: u64,
        pod: String,
        container: String,
        lines: Vec<String>,
    },
    LogLinesBatch {
        cluster_id: String,
        stream_id: u64,
        chunks: Vec<LogLineChunk>,
    },
    LogStreamStatus {
        cluster_id: String,
        stream_id: u64,
        message: String,
        is_error: bool,
    },
    LogStreamEnded {
        cluster_id: String,
        stream_id: u64,
    },
    PortForwardsLoaded {
        cluster_id: String,
        generation: u64,
        port_forwards: Vec<PersistedPortForward>,
    },
    PortForwardStarted {
        cluster_id: String,
        port_forward: PersistedPortForward,
    },
    PortForwardStopped {
        cluster_id: String,
        id: String,
    },
    PortForwardsCleared {
        cluster_id: String,
    },
    PortForwardFailed {
        cluster_id: String,
        id: Option<String>,
        message: String,
    },
    ResourceWatchUpdated {
        cluster_id: String,
        generation: u64,
        payload: ResourceWatchPayload,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NamespaceLoadStatus {
    #[default]
    Idle,
    Loading,
    Loaded,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ViewNamespaceFilter<'a> {
    pub selected: &'a [String],
    pub selection_revision: u64,
}

impl<'a> ViewNamespaceFilter<'a> {
    pub fn active_selection(&self) -> &'a [String] {
        self.selected
    }

    pub fn is_all_namespaces(&self) -> bool {
        self.selected.is_empty()
    }

    pub fn matches_resource_namespace(&self, resource_namespace: Option<&str>) -> bool {
        if self.selected.is_empty() {
            return true;
        }
        match resource_namespace {
            Some(ns) => self.selected.iter().any(|s| s == ns),
            None => false,
        }
    }

    pub fn summary_label(&self) -> String {
        match self.selected.len() {
            0 => "All Namespaces".to_string(),
            1 => self.selected[0].clone(),
            n => format!("{} +{}", self.selected[0], n - 1),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NamespaceFilterState {
    pub cluster_id: Option<String>,
    pub generation: u64,
    pub watch_generation: u64,
    pub data_revision: u64,
    pub global_selection_revision: u64,
    pub next_selection_revision: u64,
    pub selection_revisions_by_view: HashMap<WorkspaceView, u64>,
    pub status: NamespaceLoadStatus,
    pub namespaces: Vec<NamespaceInfo>,
    pub key_index: KeyIndex,
    pub error_message: Option<String>,
    pub selected_by_view: SelectedNamespacesByViewMap,
    pub dropdown_open: bool,
    pub search_query: String,
}

impl NamespaceFilterState {
    pub fn from_config(config: &OrbitConfig) -> Self {
        Self {
            selected_by_view: config.selected_namespaces_by_view_map(),
            ..Default::default()
        }
    }

    fn bump_selection_revision_for_view(&mut self, view: WorkspaceView) {
        self.next_selection_revision = self.next_selection_revision.wrapping_add(1).max(1);
        self.selection_revisions_by_view
            .insert(view, self.next_selection_revision);
    }

    fn bump_all_selection_revisions(&mut self) {
        self.global_selection_revision = self.next_selection_revision.wrapping_add(1).max(1);
        self.next_selection_revision = self.global_selection_revision;
        self.selection_revisions_by_view.clear();
    }

    pub fn needs_load_for_cluster(&self, cluster_id: &str) -> bool {
        self.cluster_id.as_deref() != Some(cluster_id) || self.status == NamespaceLoadStatus::Idle
    }

    pub fn begin_load_for_cluster(&mut self, cluster_id: &str) -> ClusterBridgeCommand {
        self.generation += 1;
        self.cluster_id = Some(cluster_id.to_string());
        self.status = NamespaceLoadStatus::Loading;
        self.namespaces.clear();
        self.key_index.clear();
        self.data_revision = self.data_revision.wrapping_add(1);
        self.bump_all_selection_revisions();
        self.error_message = None;
        self.dropdown_open = false;
        self.search_query.clear();
        ClusterBridgeCommand::LoadNamespaces {
            cluster_id: cluster_id.to_string(),
            generation: self.generation,
        }
    }

    pub fn begin_refresh(&mut self) -> Option<ClusterBridgeCommand> {
        let cluster_id = self.cluster_id.clone()?;
        self.generation += 1;
        self.status = NamespaceLoadStatus::Loading;
        self.error_message = None;
        Some(ClusterBridgeCommand::LoadNamespaces {
            cluster_id,
            generation: self.generation,
        })
    }

    pub fn reset_for_disconnected(&mut self) {
        self.generation += 1;
        self.watch_generation = self.watch_generation.wrapping_add(1);
        self.cluster_id = None;
        self.status = NamespaceLoadStatus::Idle;
        self.namespaces.clear();
        self.key_index.clear();
        self.data_revision = self.data_revision.wrapping_add(1);
        self.bump_all_selection_revisions();
        self.error_message = None;
        self.dropdown_open = false;
        self.search_query.clear();
    }

    fn prune_selected_for_cluster(&mut self, cluster_id: &str) -> Vec<(String, Vec<String>)> {
        let valid_names: HashSet<&str> = self.namespaces.iter().map(|ns| ns.name.as_str()).collect();
        let Some(views) = self.selected_by_view.get_mut(cluster_id) else {
            return Vec::new();
        };

        let mut pruned_updates = Vec::new();
        let mut empty_views = Vec::new();
        let mut bumped_views = Vec::new();

        for (view_id, current) in views.iter_mut() {
            let filtered: Vec<String> = current
                .iter()
                .filter(|name| valid_names.contains(name.as_str()))
                .cloned()
                .collect();
            if filtered.len() != current.len() {
                if filtered.is_empty() {
                    empty_views.push(view_id.clone());
                } else {
                    *current = filtered.clone();
                }
                pruned_updates.push((view_id.clone(), filtered));
                if let Some(view) = WorkspaceView::from_id(view_id) {
                    bumped_views.push(view);
                }
            }
        }

        for view_id in empty_views {
            views.remove(&view_id);
        }
        if views.is_empty() {
            self.selected_by_view.remove(cluster_id);
        }
        for view in bumped_views {
            self.bump_selection_revision_for_view(view);
        }
        pruned_updates
    }

    pub fn apply_loaded(
        &mut self,
        cluster_id: &str,
        generation: u64,
        namespaces: Vec<NamespaceInfo>,
    ) -> (bool, Vec<(String, Vec<String>)>) {
        if self.cluster_id.as_deref() != Some(cluster_id) || self.generation != generation {
            return (false, Vec::new());
        }
        self.status = NamespaceLoadStatus::Loaded;
        self.error_message = None;
        self.namespaces = namespaces;
        self.key_index.rebuild(&self.namespaces);
        self.data_revision = self.data_revision.wrapping_add(1);
        let pruned_selections = self.prune_selected_for_cluster(cluster_id);
        (true, pruned_selections)
    }

    pub fn apply_watch_update(
        &mut self,
        cluster_id: &str,
        watch_generation: u64,
        update: WatchUpdate<NamespaceInfo>,
    ) -> (bool, Vec<(String, Vec<String>)>) {
        if self.cluster_id.as_deref() != Some(cluster_id)
            || self.watch_generation != watch_generation
        {
            return (false, Vec::new());
        }
        let mutated = apply_indexed_watch_update(
            &mut self.namespaces,
            &mut self.key_index,
            &mut self.data_revision,
            update,
            |_, _| {},
        );
        self.status = NamespaceLoadStatus::Loaded;
        self.error_message = None;
        let pruned = if mutated {
            self.prune_selected_for_cluster(cluster_id)
        } else {
            Vec::new()
        };
        (mutated, pruned)
    }

    pub fn apply_failed(&mut self, cluster_id: &str, generation: u64, message: String) -> bool {
        if self.cluster_id.as_deref() != Some(cluster_id) || self.generation != generation {
            return false;
        }
        self.status = NamespaceLoadStatus::Error;
        self.error_message = Some(message);
        true
    }

    pub fn selection_revision_for_view(&self, view: WorkspaceView) -> u64 {
        if !view.supports_namespace_filter() {
            return 0;
        }
        self.selection_revisions_by_view
            .get(&view)
            .copied()
            .unwrap_or(self.global_selection_revision)
    }

    pub fn view_filter(&self, view: WorkspaceView) -> ViewNamespaceFilter<'_> {
        if !view.supports_namespace_filter() {
            return ViewNamespaceFilter {
                selected: &[],
                selection_revision: 0,
            };
        }
        let selected = self
            .cluster_id
            .as_deref()
            .and_then(|id| self.selected_by_view.get(id))
            .and_then(|views| views.get(view.id()))
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        ViewNamespaceFilter {
            selected,
            selection_revision: self.selection_revision_for_view(view),
        }
    }

    pub fn select_all_namespaces_for_view(&mut self, view: WorkspaceView) -> Option<Vec<String>> {
        if !view.supports_namespace_filter() {
            return None;
        }
        let cluster_id = self.cluster_id.as_deref()?;
        let views = self.selected_by_view.get_mut(cluster_id)?;
        if views.remove(view.id()).is_some() {
            if views.is_empty() {
                self.selected_by_view.remove(cluster_id);
            }
            self.bump_selection_revision_for_view(view);
            Some(Vec::new())
        } else {
            None
        }
    }

    pub fn toggle_namespace_for_view(
        &mut self,
        view: WorkspaceView,
        name: &str,
    ) -> Option<Vec<String>> {
        if !view.supports_namespace_filter() {
            return None;
        }
        let cluster_id = self.cluster_id.clone()?;
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return None;
        }

        let views = self.selected_by_view.entry(cluster_id.clone()).or_default();
        let entry = views.entry(view.id().to_string()).or_default();
        if let Some(pos) = entry.iter().position(|n| n == trimmed) {
            entry.remove(pos);
        } else {
            entry.push(trimmed.to_string());
        }

        let updated = entry.clone();
        if updated.is_empty() {
            views.remove(view.id());
            if views.is_empty() {
                self.selected_by_view.remove(&cluster_id);
            }
        }
        self.bump_selection_revision_for_view(view);
        Some(updated)
    }

    pub fn set_single_namespace_for_view(
        &mut self,
        view: WorkspaceView,
        name: &str,
    ) -> Option<Vec<String>> {
        if !view.supports_namespace_filter() {
            return None;
        }
        let cluster_id = self.cluster_id.clone()?;
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return None;
        }

        let target = vec![trimmed.to_string()];
        let views = self.selected_by_view.entry(cluster_id).or_default();
        if views.get(view.id()) == Some(&target) {
            return None;
        }
        views.insert(view.id().to_string(), target.clone());
        self.bump_selection_revision_for_view(view);
        Some(target)
    }

    pub fn filtered_namespaces(&self) -> Vec<&NamespaceInfo> {
        let query = self.search_query.trim().to_lowercase();
        if query.is_empty() {
            self.namespaces.iter().collect()
        } else {
            self.namespaces
                .iter()
                .filter(|ns| ns.name.to_lowercase().contains(&query))
                .collect()
        }
    }

    pub fn toggle_dropdown(&mut self) {
        self.dropdown_open = !self.dropdown_open;
        if !self.dropdown_open {
            self.search_query.clear();
        }
    }

    pub fn close_dropdown(&mut self) {
        self.dropdown_open = false;
        self.search_query.clear();
    }

    pub fn set_search_query(&mut self, query: String) {
        self.search_query = query;
    }

    #[cfg(test)]
    pub fn handle_search_key(&mut self, key: &str, key_char: Option<&str>) -> bool {
        if key == "backspace" {
            self.search_query.pop();
            return true;
        }
        if key == "escape" {
            self.close_dropdown();
            return true;
        }
        if let Some(ch) = key_char
            && !ch.chars().any(char::is_control)
        {
            self.search_query.push_str(ch);
            return true;
        }
        false
    }
}

#[derive(Debug, Clone, Default)]
pub struct NamespacesViewState {
    pub table: DataTableState,
    pub row_cache: FilteredRowsCache<NamespaceInfo>,
}

impl NamespacesViewState {
    pub fn reset_for_cluster(&mut self) {
        self.table.selected_row_key = None;
        self.table.loading = false;
        self.table.refreshing = false;
        self.row_cache.clear();
    }

    pub fn reset_for_disconnected(&mut self) {
        self.table.selected_row_key = None;
        self.table.loading = false;
        self.table.refreshing = false;
        self.row_cache.clear();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OverviewLoadStatus {
    #[default]
    Idle,
    Loading,
    Loaded,
    Error,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClusterOverviewState {
    pub cluster_id: Option<String>,
    pub generation: u64,
    pub status: OverviewLoadStatus,
    pub summary: Option<ClusterOverviewSummary>,
    pub error_message: Option<String>,
}

impl ClusterOverviewState {
    pub fn begin_load_for_cluster(&mut self, cluster_id: &str) -> ClusterBridgeCommand {
        self.generation += 1;
        self.cluster_id = Some(cluster_id.to_string());
        self.status = OverviewLoadStatus::Loading;
        self.summary = None;
        self.error_message = None;
        ClusterBridgeCommand::LoadOverview {
            cluster_id: cluster_id.to_string(),
            generation: self.generation,
        }
    }

    pub fn begin_refresh(&mut self) -> Option<ClusterBridgeCommand> {
        let cluster_id = self.cluster_id.clone()?;
        self.generation += 1;
        self.status = OverviewLoadStatus::Loading;
        self.error_message = None;
        Some(ClusterBridgeCommand::LoadOverview {
            cluster_id,
            generation: self.generation,
        })
    }

    pub fn reset_for_disconnected(&mut self) {
        self.generation += 1;
        self.cluster_id = None;
        self.status = OverviewLoadStatus::Idle;
        self.summary = None;
        self.error_message = None;
    }

    pub fn apply_loaded(
        &mut self,
        cluster_id: &str,
        generation: u64,
        summary: ClusterOverviewSummary,
    ) -> bool {
        if self.cluster_id.as_deref() == Some(cluster_id) && self.generation == generation {
            self.status = OverviewLoadStatus::Loaded;
            self.summary = Some(summary);
            self.error_message = None;
            true
        } else {
            false
        }
    }

    pub fn apply_failed(&mut self, cluster_id: &str, generation: u64, message: String) -> bool {
        if self.cluster_id.as_deref() == Some(cluster_id) && self.generation == generation {
            self.status = OverviewLoadStatus::Error;
            self.error_message = Some(message);
            true
        } else {
            false
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WorkloadsOverviewLoadStatus {
    #[default]
    Idle,
    Loading,
    Loaded,
    Error,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkloadsOverviewState {
    pub cluster_id: Option<String>,
    pub generation: u64,
    pub status: WorkloadsOverviewLoadStatus,
    pub snapshot: Option<WorkloadsOverviewSnapshot>,
    pub error_message: Option<String>,
}

impl WorkloadsOverviewState {
    pub fn needs_load_for_cluster(&self, cluster_id: &str) -> bool {
        self.cluster_id.as_deref() != Some(cluster_id)
            || self.status == WorkloadsOverviewLoadStatus::Idle
    }

    pub fn begin_load_for_cluster(&mut self, cluster_id: &str) -> ClusterBridgeCommand {
        let switching_cluster = self.cluster_id.as_deref() != Some(cluster_id);
        self.generation += 1;
        self.cluster_id = Some(cluster_id.to_string());
        self.status = WorkloadsOverviewLoadStatus::Loading;
        self.error_message = None;
        if switching_cluster {
            self.snapshot = None;
        }
        ClusterBridgeCommand::LoadWorkloadsOverview {
            cluster_id: cluster_id.to_string(),
            generation: self.generation,
        }
    }

    pub fn begin_refresh(&mut self) -> Option<ClusterBridgeCommand> {
        let cluster_id = self.cluster_id.clone()?;
        self.generation += 1;
        self.status = WorkloadsOverviewLoadStatus::Loading;
        self.error_message = None;
        Some(ClusterBridgeCommand::LoadWorkloadsOverview {
            cluster_id,
            generation: self.generation,
        })
    }

    pub fn reset_for_cluster(&mut self, cluster_id: &str) {
        self.generation += 1;
        self.cluster_id = Some(cluster_id.to_string());
        self.status = WorkloadsOverviewLoadStatus::Idle;
        self.snapshot = None;
        self.error_message = None;
    }

    pub fn reset_for_disconnected(&mut self) {
        self.generation += 1;
        self.cluster_id = None;
        self.status = WorkloadsOverviewLoadStatus::Idle;
        self.snapshot = None;
        self.error_message = None;
    }

    pub fn apply_loaded(
        &mut self,
        cluster_id: &str,
        generation: u64,
        snapshot: WorkloadsOverviewSnapshot,
    ) -> bool {
        if self.cluster_id.as_deref() == Some(cluster_id) && self.generation == generation {
            self.status = WorkloadsOverviewLoadStatus::Loaded;
            self.snapshot = Some(snapshot);
            self.error_message = None;
            true
        } else {
            false
        }
    }

    pub fn apply_failed(&mut self, cluster_id: &str, generation: u64, message: String) -> bool {
        if self.cluster_id.as_deref() == Some(cluster_id) && self.generation == generation {
            self.status = WorkloadsOverviewLoadStatus::Error;
            self.error_message = Some(message);
            true
        } else {
            false
        }
    }
}

/// Defines a cluster-scoped, generation-guarded list state machine.
/// Namespace filtering is applied client-side by the views (see `NamespaceFilterState`).
macro_rules! cluster_list_state {
    (@methods $state:ident, $status:ident, $field:ident, $item:ty, $cmd:ident) => {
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
                self.data_revision = self.data_revision.wrapping_add(1);
                self.table.selected_row_key = None;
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
            self.data_revision = self.data_revision.wrapping_add(1);
            self.error_message = None;
            self.table.selected_row_key = None;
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
                self.row_cache.clear();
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
            cluster_list_state!(@methods $state, $status, $field, $item, $cmd);
        }
    };
    (paginated: $table_id:literal, $state:ident, $status:ident, $field:ident, $item:ty, $cmd:ident) => {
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

            cluster_list_state!(@methods $state, $status, $field, $item, $cmd);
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
    LoadPods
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ServicesLoadStatus {
    #[default]
    Idle,
    Loading,
    Loaded,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ServiceTypeFilter {
    #[default]
    All,
    ClusterIP,
    NodePort,
    LoadBalancer,
    ExternalName,
}

impl ServiceTypeFilter {
    pub fn all() -> &'static [Self] {
        &[
            Self::All,
            Self::ClusterIP,
            Self::NodePort,
            Self::LoadBalancer,
            Self::ExternalName,
        ]
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::All => "All",
            Self::ClusterIP => "ClusterIP",
            Self::NodePort => "NodePort",
            Self::LoadBalancer => "LoadBalancer",
            Self::ExternalName => "ExternalName",
        }
    }

    pub fn matches(&self, service_type: &str) -> bool {
        match self {
            Self::All => true,
            Self::ClusterIP => service_type == "ClusterIP",
            Self::NodePort => service_type == "NodePort",
            Self::LoadBalancer => service_type == "LoadBalancer",
            Self::ExternalName => service_type == "ExternalName",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ServicesState {
    pub cluster_id: Option<String>,
    pub generation: u64,
    pub watch_generation: u64,
    pub data_revision: u64,
    pub status: ServicesLoadStatus,
    pub services: Vec<ServiceInfo>,
    pub key_index: KeyIndex,
    pub endpoints_by_key: HashMap<String, ServiceEndpointsSnapshot>,
    pub row_cache: FilteredRowsCache<ServiceInfo>,
    pub type_filter: ServiceTypeFilter,
    pub error_message: Option<String>,
    pub table: DataTableState,
}

impl Default for ServicesState {
    fn default() -> Self {
        Self::new()
    }
}

impl ServicesState {
    pub fn new() -> Self {
        Self {
            cluster_id: None,
            generation: 0,
            watch_generation: 0,
            data_revision: 0,
            status: ServicesLoadStatus::Idle,
            services: Vec::new(),
            key_index: KeyIndex::default(),
            endpoints_by_key: HashMap::new(),
            row_cache: FilteredRowsCache::default(),
            type_filter: ServiceTypeFilter::All,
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
            .hydrate_from_preferences("services", cluster_id, prefs, columns);
    }
    pub fn begin_load_for_cluster(&mut self, cluster_id: &str) -> ClusterBridgeCommand {
        let switching_cluster = self.cluster_id.as_deref() != Some(cluster_id);
        self.generation += 1;
        self.cluster_id = Some(cluster_id.to_string());
        self.status = ServicesLoadStatus::Loading;
        self.error_message = None;
        if switching_cluster {
            self.services.clear();
            self.key_index.clear();
            self.endpoints_by_key.clear();
            self.row_cache.clear();
            self.data_revision = self.data_revision.wrapping_add(1);
            self.type_filter = ServiceTypeFilter::All;
            self.table.selected_row_key = None;
        }
        self.table.loading = self.services.is_empty();
        self.table.refreshing = !self.services.is_empty();
        ClusterBridgeCommand::LoadServices {
            cluster_id: cluster_id.to_string(),
            generation: self.generation,
        }
    }

    pub fn begin_refresh(&mut self) -> Option<ClusterBridgeCommand> {
        let cluster_id = self.cluster_id.clone()?;
        self.generation += 1;
        self.status = ServicesLoadStatus::Loading;
        self.error_message = None;
        self.table.loading = self.services.is_empty();
        self.table.refreshing = !self.services.is_empty();
        Some(ClusterBridgeCommand::LoadServices {
            cluster_id,
            generation: self.generation,
        })
    }

    pub fn reset_for_cluster(&mut self, cluster_id: &str) {
        self.generation += 1;
        self.cluster_id = Some(cluster_id.to_string());
        self.status = ServicesLoadStatus::Idle;
        self.services.clear();
        self.key_index.clear();
        self.endpoints_by_key.clear();
        self.row_cache.clear();
        self.data_revision = self.data_revision.wrapping_add(1);
        self.type_filter = ServiceTypeFilter::All;
        self.error_message = None;
        self.table.selected_row_key = None;
        self.table.loading = false;
        self.table.refreshing = false;
    }

    pub fn reset_for_disconnected(&mut self) {
        self.generation += 1;
        self.watch_generation = self.watch_generation.wrapping_add(1);
        self.cluster_id = None;
        self.status = ServicesLoadStatus::Idle;
        self.services.clear();
        self.key_index.clear();
        self.endpoints_by_key.clear();
        self.row_cache.clear();
        self.data_revision = self.data_revision.wrapping_add(1);
        self.type_filter = ServiceTypeFilter::All;
        self.error_message = None;
        self.table.selected_row_key = None;
        self.table.loading = false;
        self.table.refreshing = false;
    }

    pub fn apply_loaded(
        &mut self,
        cluster_id: &str,
        generation: u64,
        services: Vec<ServiceInfo>,
    ) -> bool {
        if self.cluster_id.as_deref() == Some(cluster_id) && self.generation == generation {
            self.status = ServicesLoadStatus::Loaded;
            self.services = services;
            self.key_index.rebuild(&self.services);
            self.row_cache.clear();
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
        update: WatchUpdate<ServiceInfo>,
    ) -> bool {
        if self.cluster_id.as_deref() != Some(cluster_id)
            || self.watch_generation != watch_generation
        {
            return false;
        }
        let mutated = apply_indexed_watch_update(
            &mut self.services,
            &mut self.key_index,
            &mut self.data_revision,
            update,
            |existing, incoming| {
                if incoming.endpoints == "-" && incoming.endpoints_list.is_empty() {
                    incoming.endpoints = existing.endpoints.clone();
                    incoming.endpoints_list = existing.endpoints_list.clone();
                }
            },
        );
        if !self.endpoints_by_key.is_empty() {
            for (idx, svc) in self.services.iter_mut().enumerate() {
                if svc.endpoints == "-"
                    && svc.endpoints_list.is_empty()
                    && let Some(key) = self.key_index.key_at(idx)
                    && let Some(snap) = self.endpoints_by_key.get(key)
                {
                    svc.endpoints = snap.endpoints.clone();
                    svc.endpoints_list = snap.endpoints_list.clone();
                }
            }
        }
        self.status = ServicesLoadStatus::Loaded;
        self.error_message = None;
        self.table.loading = false;
        self.table.refreshing = false;
        mutated
    }

    pub fn apply_endpoints_watch_update(
        &mut self,
        cluster_id: &str,
        watch_generation: u64,
        update: WatchUpdate<ServiceEndpointsSnapshot>,
    ) -> bool {
        if self.cluster_id.as_deref() != Some(cluster_id)
            || self.watch_generation != watch_generation
        {
            return false;
        }
        let mut mutated = false;
        match update {
            WatchUpdate::Reset(entries) => {
                self.endpoints_by_key = entries.into_iter().collect();
                for (idx, svc) in self.services.iter_mut().enumerate() {
                    let key = self.key_index.key_at(idx).unwrap_or_default();
                    if let Some(snap) = self.endpoints_by_key.get(key) {
                        if svc.endpoints != snap.endpoints
                            || svc.endpoints_list != snap.endpoints_list
                        {
                            svc.endpoints = snap.endpoints.clone();
                            svc.endpoints_list = snap.endpoints_list.clone();
                            mutated = true;
                        }
                    } else if svc.endpoints != "-" || !svc.endpoints_list.is_empty() {
                        svc.endpoints = "-".to_string();
                        svc.endpoints_list.clear();
                        mutated = true;
                    }
                }
            }
            WatchUpdate::Delta(deltas) => {
                for delta in deltas {
                    match delta.action {
                        WatchAction::Applied => {
                            self.endpoints_by_key
                                .insert(delta.key.clone(), delta.item.clone());
                            if let Some(idx) = self.key_index.get(&delta.key) {
                                let svc = &mut self.services[idx];
                                if svc.endpoints != delta.item.endpoints
                                    || svc.endpoints_list != delta.item.endpoints_list
                                {
                                    svc.endpoints = delta.item.endpoints;
                                    svc.endpoints_list = delta.item.endpoints_list;
                                    mutated = true;
                                }
                            }
                        }
                        WatchAction::Deleted => {
                            self.endpoints_by_key.remove(&delta.key);
                            if let Some(idx) = self.key_index.get(&delta.key) {
                                let svc = &mut self.services[idx];
                                if svc.endpoints != "-" || !svc.endpoints_list.is_empty() {
                                    svc.endpoints = "-".to_string();
                                    svc.endpoints_list.clear();
                                    mutated = true;
                                }
                            }
                        }
                    }
                }
            }
        }
        if mutated {
            self.data_revision = self.data_revision.wrapping_add(1);
        }
        mutated
    }

    pub fn apply_failed(&mut self, cluster_id: &str, generation: u64, message: String) -> bool {
        if self.cluster_id.as_deref() == Some(cluster_id) && self.generation == generation {
            self.status = ServicesLoadStatus::Error;
            self.error_message = Some(message);
            self.table.loading = false;
            self.table.refreshing = false;
            true
        } else {
            false
        }
    }

    pub fn needs_load_for_cluster(&self, cluster_id: &str) -> bool {
        self.cluster_id.as_deref() != Some(cluster_id) || self.status == ServicesLoadStatus::Idle
    }
}

cluster_list_state!(
    IngressesState,
    IngressesLoadStatus,
    ingresses,
    IngressInfo,
    LoadIngresses
);
cluster_list_state!(
    ConfigMapsState,
    ConfigMapsLoadStatus,
    configmaps,
    ConfigMapInfo,
    LoadConfigMaps
);
cluster_list_state!(
    SecretsState,
    SecretsLoadStatus,
    secrets,
    SecretInfo,
    LoadSecrets
);
cluster_list_state!(
    PersistentVolumesState,
    PersistentVolumesLoadStatus,
    persistent_volumes,
    PersistentVolumeInfo,
    LoadPersistentVolumes
);
cluster_list_state!(
    PersistentVolumeClaimsState,
    PersistentVolumeClaimsLoadStatus,
    persistent_volume_claims,
    PersistentVolumeClaimInfo,
    LoadPersistentVolumeClaims
);
cluster_list_state!(
    NetworkPoliciesState,
    NetworkPoliciesLoadStatus,
    network_policies,
    PolicyInfo,
    LoadNetworkPolicies
);
cluster_list_state!(
    PodSecurityState,
    PodSecurityLoadStatus,
    policies,
    PolicyInfo,
    LoadPodSecurity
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
    StorageClassesState,
    StorageClassesLoadStatus,
    classes,
    StorageClassInfo,
    LoadStorageClasses
);
cluster_list_state!(
    SecurityOverviewState,
    SecurityOverviewLoadStatus,
    policies,
    PolicyInfo,
    LoadSecurityOverview
);
cluster_list_state!(
    AdmissionWebhooksState,
    AdmissionWebhooksLoadStatus,
    policies,
    PolicyInfo,
    LoadAdmissionWebhooks
);

/// Read-only list views that share the same cluster-scoped load lifecycle
/// (HPAs, StorageClasses, Security Overview, Admission Webhooks).
#[derive(Debug, Clone, Default)]
pub struct ClusterListViews {
    pub hpas: HpasState,
    pub storage_classes: StorageClassesState,
    pub security_overview: SecurityOverviewState,
    pub admission_webhooks: AdmissionWebhooksState,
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
    }

    pub fn reset_for_disconnected(&mut self) {
        self.hpas.reset_for_disconnected();
        self.storage_classes.reset_for_disconnected();
        self.security_overview.reset_for_disconnected();
        self.admission_webhooks.reset_for_disconnected();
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
            _ => return false,
        }
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResourceQuotasLoadStatus {
    #[default]
    Idle,
    Loading,
    Loaded,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResourceQuotaKindFilter {
    #[default]
    All,
    ResourceQuota,
    LimitRange,
}

impl ResourceQuotaKindFilter {
    pub const ALL_OPTIONS: [Self; 3] = [Self::All, Self::ResourceQuota, Self::LimitRange];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::ResourceQuota => "ResourceQuota",
            Self::LimitRange => "LimitRange",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ResourceQuotasState {
    pub cluster_id: Option<String>,
    pub generation: u64,
    pub watch_generation: u64,
    pub data_revision: u64,
    pub status: ResourceQuotasLoadStatus,
    pub policies: Vec<PolicyInfo>,
    pub key_index: KeyIndex,
    pub row_cache: FilteredRowsCache<PolicyInfo>,
    pub kind_filter: ResourceQuotaKindFilter,
    pub error_message: Option<String>,
    pub table: DataTableState,
}

impl ResourceQuotasState {
    pub fn set_kind_filter(&mut self, filter: ResourceQuotaKindFilter) {
        self.kind_filter = filter;
    }

    pub fn begin_load_for_cluster(&mut self, cluster_id: &str) -> ClusterBridgeCommand {
        let switching_cluster = self.cluster_id.as_deref() != Some(cluster_id);
        self.generation += 1;
        self.cluster_id = Some(cluster_id.to_string());
        self.status = ResourceQuotasLoadStatus::Loading;
        self.error_message = None;
        if switching_cluster {
            self.policies.clear();
            self.key_index.clear();
            self.row_cache.clear();
            self.data_revision = self.data_revision.wrapping_add(1);
            self.kind_filter = ResourceQuotaKindFilter::All;
            self.table.selected_row_key = None;
        }
        self.table.loading = self.policies.is_empty();
        self.table.refreshing = !self.policies.is_empty();
        ClusterBridgeCommand::LoadResourceQuotas {
            cluster_id: cluster_id.to_string(),
            generation: self.generation,
        }
    }

    pub fn begin_refresh(&mut self) -> Option<ClusterBridgeCommand> {
        let cluster_id = self.cluster_id.clone()?;
        self.generation += 1;
        self.status = ResourceQuotasLoadStatus::Loading;
        self.error_message = None;
        self.table.loading = self.policies.is_empty();
        self.table.refreshing = !self.policies.is_empty();
        Some(ClusterBridgeCommand::LoadResourceQuotas {
            cluster_id,
            generation: self.generation,
        })
    }

    pub fn reset_for_cluster(&mut self, cluster_id: &str) {
        self.generation += 1;
        self.cluster_id = Some(cluster_id.to_string());
        self.status = ResourceQuotasLoadStatus::Idle;
        self.policies.clear();
        self.key_index.clear();
        self.row_cache.clear();
        self.data_revision = self.data_revision.wrapping_add(1);
        self.kind_filter = ResourceQuotaKindFilter::All;
        self.error_message = None;
        self.table.selected_row_key = None;
        self.table.loading = false;
        self.table.refreshing = false;
    }

    pub fn reset_for_disconnected(&mut self) {
        self.generation += 1;
        self.watch_generation = self.watch_generation.wrapping_add(1);
        self.cluster_id = None;
        self.status = ResourceQuotasLoadStatus::Idle;
        self.policies.clear();
        self.key_index.clear();
        self.row_cache.clear();
        self.data_revision = self.data_revision.wrapping_add(1);
        self.kind_filter = ResourceQuotaKindFilter::All;
        self.error_message = None;
        self.table.selected_row_key = None;
        self.table.loading = false;
        self.table.refreshing = false;
    }

    pub fn apply_loaded(
        &mut self,
        cluster_id: &str,
        generation: u64,
        policies: Vec<PolicyInfo>,
    ) -> bool {
        if self.cluster_id.as_deref() == Some(cluster_id) && self.generation == generation {
            self.status = ResourceQuotasLoadStatus::Loaded;
            self.policies = policies;
            self.key_index.rebuild(&self.policies);
            self.row_cache.clear();
            self.data_revision = self.data_revision.wrapping_add(1);
            self.error_message = None;
            self.table.loading = false;
            self.table.refreshing = false;
            true
        } else {
            false
        }
    }

    pub fn apply_watch_update_prefixed(
        &mut self,
        cluster_id: &str,
        watch_generation: u64,
        prefix: &str,
        update: WatchUpdate<PolicyInfo>,
    ) -> bool {
        if self.cluster_id.as_deref() != Some(cluster_id)
            || self.watch_generation != watch_generation
        {
            return false;
        }
        let mutated = apply_indexed_watch_update_prefixed(
            &mut self.policies,
            &mut self.key_index,
            &mut self.data_revision,
            prefix,
            update,
        );
        self.status = ResourceQuotasLoadStatus::Loaded;
        self.error_message = None;
        self.table.loading = false;
        self.table.refreshing = false;
        mutated
    }

    pub fn apply_failed(&mut self, cluster_id: &str, generation: u64, message: String) -> bool {
        if self.cluster_id.as_deref() == Some(cluster_id) && self.generation == generation {
            self.status = ResourceQuotasLoadStatus::Error;
            self.error_message = Some(message);
            self.table.loading = false;
            self.table.refreshing = false;
            true
        } else {
            false
        }
    }

    pub fn needs_load_for_cluster(&self, cluster_id: &str) -> bool {
        self.cluster_id.as_deref() != Some(cluster_id)
            || self.status == ResourceQuotasLoadStatus::Idle
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StorageOverviewLoadStatus {
    #[default]
    Idle,
    Loading,
    Loaded,
    Error,
}

#[derive(Debug, Clone, Default)]
pub struct StorageOverviewState {
    pub cluster_id: Option<String>,
    pub generation: u64,
    pub status: StorageOverviewLoadStatus,
    pub snapshot: Option<StorageOverviewSnapshot>,
    pub error_message: Option<String>,
}

impl StorageOverviewState {
    pub fn begin_load_for_cluster(&mut self, cluster_id: &str) -> ClusterBridgeCommand {
        let switching_cluster = self.cluster_id.as_deref() != Some(cluster_id);
        self.generation += 1;
        self.cluster_id = Some(cluster_id.to_string());
        self.status = StorageOverviewLoadStatus::Loading;
        self.error_message = None;
        if switching_cluster {
            self.snapshot = None;
        }
        ClusterBridgeCommand::LoadStorageOverview {
            cluster_id: cluster_id.to_string(),
            generation: self.generation,
        }
    }

    pub fn begin_refresh(&mut self) -> Option<ClusterBridgeCommand> {
        let cluster_id = self.cluster_id.clone()?;
        self.generation += 1;
        self.status = StorageOverviewLoadStatus::Loading;
        self.error_message = None;
        Some(ClusterBridgeCommand::LoadStorageOverview {
            cluster_id,
            generation: self.generation,
        })
    }

    pub fn reset_for_cluster(&mut self, cluster_id: &str) {
        self.generation += 1;
        self.cluster_id = Some(cluster_id.to_string());
        self.status = StorageOverviewLoadStatus::Idle;
        self.snapshot = None;
        self.error_message = None;
    }

    pub fn reset_for_disconnected(&mut self) {
        self.generation += 1;
        self.cluster_id = None;
        self.status = StorageOverviewLoadStatus::Idle;
        self.snapshot = None;
        self.error_message = None;
    }

    pub fn apply_loaded(
        &mut self,
        cluster_id: &str,
        generation: u64,
        snapshot: StorageOverviewSnapshot,
    ) -> bool {
        if self.cluster_id.as_deref() == Some(cluster_id) && self.generation == generation {
            self.status = StorageOverviewLoadStatus::Loaded;
            self.snapshot = Some(snapshot);
            self.error_message = None;
            true
        } else {
            false
        }
    }

    pub fn apply_failed(&mut self, cluster_id: &str, generation: u64, message: String) -> bool {
        if self.cluster_id.as_deref() == Some(cluster_id) && self.generation == generation {
            self.status = StorageOverviewLoadStatus::Error;
            self.error_message = Some(message);
            true
        } else {
            false
        }
    }

    pub fn needs_load_for_cluster(&self, cluster_id: &str) -> bool {
        self.cluster_id.as_deref() != Some(cluster_id)
            || self.status == StorageOverviewLoadStatus::Idle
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EventsLoadStatus {
    #[default]
    Idle,
    Loading,
    Loaded,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EventTypeFilter {
    #[default]
    All,
    Normal,
    Warning,
}

impl EventTypeFilter {
    pub fn matches(self, event_type: &str) -> bool {
        match self {
            Self::All => true,
            Self::Normal => event_type.eq_ignore_ascii_case("normal"),
            Self::Warning => event_type.eq_ignore_ascii_case("warning"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct EventsState {
    pub cluster_id: Option<String>,
    pub generation: u64,
    pub watch_generation: u64,
    pub data_revision: u64,
    pub status: EventsLoadStatus,
    pub events: Vec<EventInfo>,
    pub key_index: KeyIndex,
    pub row_cache: FilteredRowsCache<EventInfo>,
    pub type_filter: EventTypeFilter,
    pub error_message: Option<String>,
    pub table: DataTableState,
}

impl Default for EventsState {
    fn default() -> Self {
        Self::new()
    }
}

impl EventsState {
    pub fn new() -> Self {
        Self {
            cluster_id: None,
            generation: 0,
            watch_generation: 0,
            data_revision: 0,
            status: EventsLoadStatus::Idle,
            events: Vec::new(),
            key_index: KeyIndex::default(),
            row_cache: FilteredRowsCache::default(),
            type_filter: EventTypeFilter::All,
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
            .hydrate_from_preferences("events", cluster_id, prefs, columns);
    }
    pub fn begin_load_for_cluster(&mut self, cluster_id: &str) -> ClusterBridgeCommand {
        let switching_cluster = self.cluster_id.as_deref() != Some(cluster_id);
        self.generation += 1;
        self.cluster_id = Some(cluster_id.to_string());
        self.status = EventsLoadStatus::Loading;
        self.error_message = None;
        if switching_cluster {
            self.events.clear();
            self.key_index.clear();
            self.row_cache.clear();
            self.data_revision = self.data_revision.wrapping_add(1);
            self.type_filter = EventTypeFilter::All;
            self.table.selected_row_key = None;
        }
        self.table.loading = self.events.is_empty();
        self.table.refreshing = !self.events.is_empty();
        ClusterBridgeCommand::LoadEvents {
            cluster_id: cluster_id.to_string(),
            generation: self.generation,
        }
    }

    pub fn begin_refresh(&mut self) -> Option<ClusterBridgeCommand> {
        let cluster_id = self.cluster_id.clone()?;
        self.generation += 1;
        self.status = EventsLoadStatus::Loading;
        self.error_message = None;
        self.table.loading = self.events.is_empty();
        self.table.refreshing = !self.events.is_empty();
        Some(ClusterBridgeCommand::LoadEvents {
            cluster_id,
            generation: self.generation,
        })
    }

    pub fn reset_for_cluster(&mut self, cluster_id: &str) {
        self.generation += 1;
        self.cluster_id = Some(cluster_id.to_string());
        self.status = EventsLoadStatus::Idle;
        self.events.clear();
        self.key_index.clear();
        self.row_cache.clear();
        self.data_revision = self.data_revision.wrapping_add(1);
        self.type_filter = EventTypeFilter::All;
        self.error_message = None;
        self.table.selected_row_key = None;
        self.table.loading = false;
        self.table.refreshing = false;
    }

    pub fn reset_for_disconnected(&mut self) {
        self.generation += 1;
        self.watch_generation = self.watch_generation.wrapping_add(1);
        self.cluster_id = None;
        self.status = EventsLoadStatus::Idle;
        self.events.clear();
        self.key_index.clear();
        self.row_cache.clear();
        self.data_revision = self.data_revision.wrapping_add(1);
        self.type_filter = EventTypeFilter::All;
        self.error_message = None;
        self.table.selected_row_key = None;
        self.table.loading = false;
        self.table.refreshing = false;
    }

    fn enforce_retention_cap(&mut self) {
        if self.events.len() <= MAX_RETAINED_EVENTS {
            return;
        }
        let excess = self.events.len() - MAX_RETAINED_EVENTS;
        self.events.drain(0..excess);
        self.key_index.rebuild(&self.events);
    }

    pub fn apply_loaded(
        &mut self,
        cluster_id: &str,
        generation: u64,
        mut events: Vec<EventInfo>,
    ) -> bool {
        if self.cluster_id.as_deref() == Some(cluster_id) && self.generation == generation {
            if events.len() > MAX_RETAINED_EVENTS {
                let excess = events.len() - MAX_RETAINED_EVENTS;
                events.drain(0..excess);
            }
            self.status = EventsLoadStatus::Loaded;
            self.events = events;
            self.key_index.rebuild(&self.events);
            self.row_cache.clear();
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
        update: WatchUpdate<EventInfo>,
    ) -> bool {
        if self.cluster_id.as_deref() != Some(cluster_id)
            || self.watch_generation != watch_generation
        {
            return false;
        }
        let mutated = apply_indexed_watch_update(
            &mut self.events,
            &mut self.key_index,
            &mut self.data_revision,
            update,
            |_, _| {},
        );
        self.enforce_retention_cap();
        self.status = EventsLoadStatus::Loaded;
        self.error_message = None;
        self.table.loading = false;
        self.table.refreshing = false;
        mutated
    }

    pub fn apply_failed(&mut self, cluster_id: &str, generation: u64, message: String) -> bool {
        if self.cluster_id.as_deref() == Some(cluster_id) && self.generation == generation {
            self.status = EventsLoadStatus::Error;
            self.error_message = Some(message);
            self.table.loading = false;
            self.table.refreshing = false;
            true
        } else {
            false
        }
    }

    pub fn needs_load_for_cluster(&self, cluster_id: &str) -> bool {
        self.cluster_id.as_deref() != Some(cluster_id) || self.status == EventsLoadStatus::Idle
    }

    pub fn set_type_filter(&mut self, filter: EventTypeFilter) {
        self.type_filter = filter;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PortForwardsLoadStatus {
    #[default]
    Idle,
    Loading,
    Loaded,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PortForwardKindFilter {
    #[default]
    All,
    Service,
    Pod,
    Deployment,
    StatefulSet,
    ReplicaSet,
}

impl PortForwardKindFilter {
    pub fn all() -> &'static [Self] {
        &[
            Self::All,
            Self::Service,
            Self::Pod,
            Self::Deployment,
            Self::StatefulSet,
            Self::ReplicaSet,
        ]
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::All => "All Kinds",
            Self::Service => "Service",
            Self::Pod => "Pod",
            Self::Deployment => "Deployment",
            Self::StatefulSet => "StatefulSet",
            Self::ReplicaSet => "ReplicaSet",
        }
    }

    pub fn matches_kind(&self, kind: &str) -> bool {
        match self {
            Self::All => true,
            Self::Service => kind.eq_ignore_ascii_case("Service"),
            Self::Pod => kind.eq_ignore_ascii_case("Pod"),
            Self::Deployment => kind.eq_ignore_ascii_case("Deployment"),
            Self::StatefulSet => kind.eq_ignore_ascii_case("StatefulSet"),
            Self::ReplicaSet => kind.eq_ignore_ascii_case("ReplicaSet"),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct PortForwardsState {
    pub cluster_id: Option<String>,
    pub generation: u64,
    pub status: PortForwardsLoadStatus,
    pub port_forwards: Vec<PersistedPortForward>,
    pub stopping_ids: HashSet<String>,
    pub selected_ids: HashSet<String>,
    pub kind_filter: PortForwardKindFilter,
    pub search_query: String,
    pub search_focused: bool,
    pub table: DataTableState,
    pub error_message: Option<String>,
    pending_load_generation: Option<u64>,
    pending_load_cleared: bool,
    pending_load_changes: HashMap<String, Option<PersistedPortForward>>,
}

impl PortForwardsState {
    pub fn needs_load_for_cluster(&self, cluster_id: &str) -> bool {
        self.cluster_id.as_deref() != Some(cluster_id)
            || self.status == PortForwardsLoadStatus::Idle
    }

    pub fn begin_load_for_cluster(&mut self, cluster_id: &str) -> ClusterBridgeCommand {
        let switching_cluster = self.cluster_id.as_deref() != Some(cluster_id);
        self.generation += 1;
        self.pending_load_generation = Some(self.generation);
        self.pending_load_cleared = false;
        self.pending_load_changes.clear();
        self.cluster_id = Some(cluster_id.to_string());
        self.status = PortForwardsLoadStatus::Loading;
        self.error_message = None;
        if switching_cluster {
            self.port_forwards.clear();
            self.stopping_ids.clear();
            self.selected_ids.clear();
            self.kind_filter = PortForwardKindFilter::All;
            self.search_query.clear();
            self.search_focused = false;
            self.table.selected_row_key = None;
        }
        self.table.loading = self.port_forwards.is_empty();
        self.table.refreshing = !self.port_forwards.is_empty();
        ClusterBridgeCommand::LoadPortForwards {
            cluster_id: cluster_id.to_string(),
            generation: self.generation,
        }
    }

    pub fn begin_refresh(&mut self) -> Option<ClusterBridgeCommand> {
        let cluster_id = self.cluster_id.clone()?;
        self.generation += 1;
        self.pending_load_generation = Some(self.generation);
        self.pending_load_cleared = false;
        self.pending_load_changes.clear();
        self.status = PortForwardsLoadStatus::Loading;
        self.error_message = None;
        self.table.loading = self.port_forwards.is_empty();
        self.table.refreshing = !self.port_forwards.is_empty();
        Some(ClusterBridgeCommand::LoadPortForwards {
            cluster_id,
            generation: self.generation,
        })
    }

    pub fn reset_for_cluster(&mut self, cluster_id: &str) {
        self.generation += 1;
        self.pending_load_generation = None;
        self.pending_load_cleared = false;
        self.pending_load_changes.clear();
        self.cluster_id = Some(cluster_id.to_string());
        self.status = PortForwardsLoadStatus::Idle;
        self.port_forwards.clear();
        self.stopping_ids.clear();
        self.selected_ids.clear();
        self.kind_filter = PortForwardKindFilter::All;
        self.search_query.clear();
        self.search_focused = false;
        self.error_message = None;
        self.table.selected_row_key = None;
        self.table.loading = false;
        self.table.refreshing = false;
    }

    pub fn reset_for_disconnected(&mut self) {
        self.generation += 1;
        self.pending_load_generation = None;
        self.pending_load_cleared = false;
        self.pending_load_changes.clear();
        self.cluster_id = None;
        self.status = PortForwardsLoadStatus::Idle;
        self.port_forwards.clear();
        self.stopping_ids.clear();
        self.selected_ids.clear();
        self.kind_filter = PortForwardKindFilter::All;
        self.search_query.clear();
        self.search_focused = false;
        self.error_message = None;
        self.table.selected_row_key = None;
        self.table.loading = false;
        self.table.refreshing = false;
    }

    pub fn apply_loaded(
        &mut self,
        cluster_id: &str,
        generation: u64,
        mut port_forwards: Vec<PersistedPortForward>,
    ) -> bool {
        if self.cluster_id.as_deref() == Some(cluster_id) && self.generation == generation {
            self.status = PortForwardsLoadStatus::Loaded;
            if self.pending_load_generation == Some(generation) {
                if self.pending_load_cleared {
                    port_forwards.clear();
                }
                for (id, changed) in std::mem::take(&mut self.pending_load_changes) {
                    port_forwards.retain(|pf| pf.id != id);
                    if let Some(port_forward) = changed {
                        port_forwards.push(port_forward);
                    }
                }
                self.pending_load_generation = None;
                self.pending_load_cleared = false;
            }
            self.port_forwards = port_forwards;
            let active_ids: HashSet<&str> =
                self.port_forwards.iter().map(|pf| pf.id.as_str()).collect();
            self.stopping_ids
                .retain(|id| active_ids.contains(id.as_str()));
            self.selected_ids
                .retain(|id| active_ids.contains(id.as_str()));
            self.error_message = None;
            self.table.loading = false;
            self.table.refreshing = false;
            true
        } else {
            false
        }
    }

    pub fn apply_started(&mut self, cluster_id: &str, port_forward: PersistedPortForward) -> bool {
        if self.cluster_id.as_deref() != Some(cluster_id) {
            return false;
        }
        if self.pending_load_generation.is_some() {
            self.pending_load_changes
                .insert(port_forward.id.clone(), Some(port_forward.clone()));
        }
        self.stopping_ids.remove(&port_forward.id);
        self.port_forwards.retain(|pf| pf.id != port_forward.id);
        self.port_forwards.push(port_forward);
        self.status = PortForwardsLoadStatus::Loaded;
        self.error_message = None;
        self.table.loading = false;
        self.table.refreshing = false;
        true
    }

    pub fn apply_stopped(&mut self, cluster_id: &str, id: &str) -> bool {
        if self.cluster_id.as_deref() != Some(cluster_id) {
            return false;
        }
        if self.pending_load_generation.is_some() {
            self.pending_load_changes.insert(id.to_string(), None);
        }
        self.stopping_ids.remove(id);
        self.selected_ids.remove(id);
        self.port_forwards.retain(|pf| pf.id != id);
        if self.table.selected_row_key.as_deref() == Some(id) {
            self.table.selected_row_key = None;
        }
        true
    }

    pub fn apply_cleared(&mut self, cluster_id: &str) -> bool {
        if self.cluster_id.as_deref() != Some(cluster_id) {
            return false;
        }
        if self.pending_load_generation.is_some() {
            self.pending_load_cleared = true;
            self.pending_load_changes.clear();
        }
        self.stopping_ids.clear();
        self.selected_ids.clear();
        self.port_forwards.clear();
        self.table.selected_row_key = None;
        self.status = PortForwardsLoadStatus::Loaded;
        self.error_message = None;
        self.table.loading = false;
        self.table.refreshing = false;
        true
    }

    pub fn apply_failed(&mut self, cluster_id: &str, id: Option<&str>, message: String) -> bool {
        if self.cluster_id.as_deref() != Some(cluster_id) {
            return false;
        }
        if let Some(forward_id) = id {
            self.stopping_ids.remove(forward_id);
        }
        self.error_message = Some(message);
        self.table.loading = false;
        self.table.refreshing = false;
        true
    }

    pub fn mark_stopping(&mut self, id: &str) {
        self.stopping_ids.insert(id.to_string());
    }

    pub fn toggle_select(&mut self, id: &str) {
        if !self.selected_ids.remove(id) {
            self.selected_ids.insert(id.to_string());
        }
    }

    pub fn toggle_select_all_visible(&mut self, visible_ids: &[String]) {
        if visible_ids.is_empty() {
            return;
        }
        let all_selected = visible_ids.iter().all(|id| self.selected_ids.contains(id));
        if all_selected {
            for id in visible_ids {
                self.selected_ids.remove(id);
            }
        } else {
            for id in visible_ids {
                self.selected_ids.insert(id.clone());
            }
        }
    }

    pub fn clear_selection(&mut self) {
        self.selected_ids.clear();
    }

    pub fn set_kind_filter(&mut self, filter: PortForwardKindFilter) {
        self.kind_filter = filter;
    }

    pub fn handle_search_key(&mut self, key: &str, key_char: Option<&str>) -> bool {
        if !self.search_focused {
            return false;
        }
        if key == "escape" {
            if self.search_query.is_empty() {
                self.search_focused = false;
            } else {
                self.search_query.clear();
            }
            return true;
        }
        if key == "backspace" {
            self.search_query.pop();
            return true;
        }
        if let Some(ch_str) = key_char {
            let mut chars = ch_str.chars();
            if let (Some(ch), None) = (chars.next(), chars.next())
                && !ch.is_control()
            {
                self.search_query.push(ch);
                return true;
            }
        }
        false
    }

    pub fn has_local_port(&self, local_port: u16) -> bool {
        self.port_forwards
            .iter()
            .any(|pf| pf.local_port == local_port)
    }
}

#[derive(Debug, Clone)]
pub struct ClusterSwitcherState {
    pub clusters: Vec<ClusterInfo>,
    pub active_cluster_id: Option<String>,
    pub active_profile: Option<UserProfileInfo>,
    pub connection_state: ClusterConnectionState,
    pub dropdown_open: bool,
    pub kubeconfig_error: Option<String>,
    pub error_banner_dismissed: bool,
}

impl Default for ClusterSwitcherState {
    fn default() -> Self {
        Self::new()
    }
}

impl ClusterSwitcherState {
    pub fn new() -> Self {
        Self {
            clusters: Vec::new(),
            active_cluster_id: None,
            active_profile: None,
            connection_state: ClusterConnectionState::Disconnected,
            dropdown_open: false,
            kubeconfig_error: None,
            error_banner_dismissed: false,
        }
    }

    pub fn toggle_dropdown(&mut self) {
        self.dropdown_open = !self.dropdown_open;
    }

    pub fn close_dropdown(&mut self) {
        self.dropdown_open = false;
    }

    pub fn begin_switch(&mut self, cluster_id: &str) -> Option<ClusterBridgeCommand> {
        self.dropdown_open = false;
        if let ClusterConnectionState::Connecting {
            cluster_id: ref current,
            ..
        } = self.connection_state
            && current == cluster_id
        {
            return None;
        }

        let display_name = self.cluster_display_name(cluster_id);
        self.connection_state = ClusterConnectionState::Connecting {
            cluster_id: cluster_id.to_string(),
            display_name,
        };
        Some(ClusterBridgeCommand::SwitchCluster {
            cluster_id: cluster_id.to_string(),
        })
    }

    pub fn begin_reconnect(&mut self) -> Option<ClusterBridgeCommand> {
        if matches!(
            self.connection_state,
            ClusterConnectionState::Connecting { .. }
        ) {
            return None;
        }

        let target_cluster_id =
            self.active_cluster_id
                .clone()
                .or_else(|| match &self.connection_state {
                    ClusterConnectionState::Unreachable { cluster_id, .. } => {
                        Some(cluster_id.clone())
                    }
                    ClusterConnectionState::Error { cluster_id, .. } => cluster_id.clone(),
                    _ => None,
                })?;

        self.dropdown_open = false;
        let display_name = self.cluster_display_name(&target_cluster_id);
        self.connection_state = ClusterConnectionState::Connecting {
            cluster_id: target_cluster_id.clone(),
            display_name,
        };

        if self.active_cluster_id.is_some() {
            Some(ClusterBridgeCommand::ReconnectActiveCluster)
        } else {
            Some(ClusterBridgeCommand::SwitchCluster {
                cluster_id: target_cluster_id,
            })
        }
    }

    pub fn begin_disconnect(&mut self) -> Option<ClusterBridgeCommand> {
        if self.connection_state == ClusterConnectionState::Disconnected
            && self.active_cluster_id.is_none()
        {
            return None;
        }

        self.dropdown_open = false;
        self.active_cluster_id = None;
        self.active_profile = None;
        self.connection_state = ClusterConnectionState::Disconnected;
        self.error_banner_dismissed = false;
        Some(ClusterBridgeCommand::DisconnectCluster)
    }

    pub fn dismiss_error_banner(&mut self) {
        self.error_banner_dismissed = true;
    }

    pub fn apply_event(&mut self, event: ClusterBridgeEvent) {
        match event {
            ClusterBridgeEvent::ContextsLoaded {
                clusters,
                kubeconfig_error,
            } => {
                self.clusters = clusters;
                self.kubeconfig_error = kubeconfig_error;
                if self.kubeconfig_error.is_some() {
                    self.error_banner_dismissed = false;
                }
            }
            ClusterBridgeEvent::ClusterConnected {
                outcome,
                clusters,
                profile,
            } => {
                self.clusters = clusters;
                self.active_cluster_id = Some(outcome.context_name.clone());
                let display_name = self.cluster_display_name(&outcome.context_name);
                self.active_profile = Some(profile);
                self.connection_state = ClusterConnectionState::Connected {
                    cluster_id: outcome.context_name,
                    display_name,
                    k8s_version: outcome.k8s_version,
                };
                self.error_banner_dismissed = false;
            }
            ClusterBridgeEvent::ClusterUnreachable {
                outcome,
                clusters,
                profile,
            } => {
                self.clusters = clusters;
                self.active_cluster_id = Some(outcome.context_name.clone());
                let display_name = self.cluster_display_name(&outcome.context_name);
                let server_url = profile.server_url.clone().or_else(|| {
                    self.clusters
                        .iter()
                        .find(|c| c.id == outcome.context_name)
                        .and_then(|c| c.server_url.clone())
                });
                self.active_profile = Some(profile);
                self.connection_state = ClusterConnectionState::Unreachable {
                    cluster_id: outcome.context_name,
                    display_name,
                    server_url,
                    error_message: outcome
                        .error_message
                        .unwrap_or_else(|| "Cluster API server is unreachable".to_string()),
                };
                self.error_banner_dismissed = false;
            }
            ClusterBridgeEvent::ConnectionError {
                cluster_id,
                message,
                clusters,
            } => {
                self.clusters = clusters;
                let display_name = cluster_id
                    .as_deref()
                    .map(|id| self.cluster_display_name(id));
                self.connection_state = ClusterConnectionState::Error {
                    cluster_id,
                    display_name,
                    error_message: message,
                };
                self.error_banner_dismissed = false;
            }
            ClusterBridgeEvent::OverviewLoaded { .. }
            | ClusterBridgeEvent::OverviewLoadFailed { .. }
            | ClusterBridgeEvent::NamespacesLoaded { .. }
            | ClusterBridgeEvent::NamespacesLoadFailed { .. }
            | ClusterBridgeEvent::WorkloadsOverviewLoaded { .. }
            | ClusterBridgeEvent::WorkloadsOverviewLoadFailed { .. }
            | ClusterBridgeEvent::DeploymentsLoaded { .. }
            | ClusterBridgeEvent::DeploymentsLoadFailed { .. }
            | ClusterBridgeEvent::StatefulSetsLoaded { .. }
            | ClusterBridgeEvent::StatefulSetsLoadFailed { .. }
            | ClusterBridgeEvent::DaemonSetsLoaded { .. }
            | ClusterBridgeEvent::DaemonSetsLoadFailed { .. }
            | ClusterBridgeEvent::ReplicaSetsLoaded { .. }
            | ClusterBridgeEvent::ReplicaSetsLoadFailed { .. }
            | ClusterBridgeEvent::JobsLoaded { .. }
            | ClusterBridgeEvent::JobsLoadFailed { .. }
            | ClusterBridgeEvent::CronJobsLoaded { .. }
            | ClusterBridgeEvent::CronJobsLoadFailed { .. }
            | ClusterBridgeEvent::PodsLoaded { .. }
            | ClusterBridgeEvent::PodsLoadFailed { .. }
            | ClusterBridgeEvent::ServicesLoaded { .. }
            | ClusterBridgeEvent::ServicesLoadFailed { .. }
            | ClusterBridgeEvent::IngressesLoaded { .. }
            | ClusterBridgeEvent::IngressesLoadFailed { .. }
            | ClusterBridgeEvent::ConfigMapsLoaded { .. }
            | ClusterBridgeEvent::ConfigMapsLoadFailed { .. }
            | ClusterBridgeEvent::SecretsLoaded { .. }
            | ClusterBridgeEvent::SecretsLoadFailed { .. }
            | ClusterBridgeEvent::PersistentVolumesLoaded { .. }
            | ClusterBridgeEvent::PersistentVolumesLoadFailed { .. }
            | ClusterBridgeEvent::PersistentVolumeClaimsLoaded { .. }
            | ClusterBridgeEvent::PersistentVolumeClaimsLoadFailed { .. }
            | ClusterBridgeEvent::StorageOverviewLoaded { .. }
            | ClusterBridgeEvent::StorageOverviewLoadFailed { .. }
            | ClusterBridgeEvent::NetworkPoliciesLoaded { .. }
            | ClusterBridgeEvent::NetworkPoliciesLoadFailed { .. }
            | ClusterBridgeEvent::PodSecurityLoaded { .. }
            | ClusterBridgeEvent::PodSecurityLoadFailed { .. }
            | ClusterBridgeEvent::HpasLoaded { .. }
            | ClusterBridgeEvent::HpasLoadFailed { .. }
            | ClusterBridgeEvent::StorageClassesLoaded { .. }
            | ClusterBridgeEvent::StorageClassesLoadFailed { .. }
            | ClusterBridgeEvent::SecurityOverviewLoaded { .. }
            | ClusterBridgeEvent::SecurityOverviewLoadFailed { .. }
            | ClusterBridgeEvent::AdmissionWebhooksLoaded { .. }
            | ClusterBridgeEvent::AdmissionWebhooksLoadFailed { .. }
            | ClusterBridgeEvent::ResourceQuotasLoaded { .. }
            | ClusterBridgeEvent::ResourceQuotasLoadFailed { .. }
            | ClusterBridgeEvent::NodesLoaded { .. }
            | ClusterBridgeEvent::NodesLoadFailed { .. }
            | ClusterBridgeEvent::EventsLoaded { .. }
            | ClusterBridgeEvent::EventsLoadFailed { .. }
            | ClusterBridgeEvent::ResourceYamlLoaded { .. }
            | ClusterBridgeEvent::ResourceYamlLoadFailed { .. }
            | ClusterBridgeEvent::WorkloadActionSucceeded { .. }
            | ClusterBridgeEvent::WorkloadActionFailed { .. }
            | ClusterBridgeEvent::LogTargetsResolved { .. }
            | ClusterBridgeEvent::LogLinesReceived { .. }
            | ClusterBridgeEvent::LogLinesBatch { .. }
            | ClusterBridgeEvent::LogStreamStatus { .. }
            | ClusterBridgeEvent::LogStreamEnded { .. } => {}
            ClusterBridgeEvent::ClusterAdded {
                clusters,
                switch_outcome,
                profile,
                ..
            } => {
                self.clusters = clusters;
                if let Some(outcome) = switch_outcome {
                    self.active_cluster_id = Some(outcome.context_name.clone());
                    let display_name = self.cluster_display_name(&outcome.context_name);
                    if let Some(p) = profile.clone() {
                        self.active_profile = Some(p);
                    }
                    if outcome.healthy {
                        self.connection_state = ClusterConnectionState::Connected {
                            cluster_id: outcome.context_name,
                            display_name,
                            k8s_version: outcome.k8s_version,
                        };
                    } else {
                        let server_url = profile.and_then(|p| p.server_url).or_else(|| {
                            self.clusters
                                .iter()
                                .find(|c| c.id == outcome.context_name)
                                .and_then(|c| c.server_url.clone())
                        });
                        self.connection_state = ClusterConnectionState::Unreachable {
                            cluster_id: outcome.context_name,
                            display_name,
                            server_url,
                            error_message: outcome
                                .error_message
                                .unwrap_or_else(|| "Cluster API server is unreachable".to_string()),
                        };
                    }
                    self.error_banner_dismissed = false;
                }
            }
            ClusterBridgeEvent::ClusterDisconnected { clusters, .. } => {
                self.clusters = clusters;
                self.active_cluster_id = None;
                self.active_profile = None;
                self.connection_state = ClusterConnectionState::Disconnected;
                self.dropdown_open = false;
            }
            ClusterBridgeEvent::AddClusterFailed { .. }
            | ClusterBridgeEvent::SettingsSaveFailed { .. }
            | ClusterBridgeEvent::PortForwardsLoaded { .. }
            | ClusterBridgeEvent::PortForwardStarted { .. }
            | ClusterBridgeEvent::PortForwardStopped { .. }
            | ClusterBridgeEvent::PortForwardsCleared { .. }
            | ClusterBridgeEvent::PortForwardFailed { .. }
            | ClusterBridgeEvent::ResourceForEditLoaded { .. }
            | ClusterBridgeEvent::ResourceForEditLoadFailed { .. }
            | ClusterBridgeEvent::ResourceApplied { .. }
            | ClusterBridgeEvent::ResourceApplyFailed { .. }
            | ClusterBridgeEvent::ResourceCreated { .. }
            | ClusterBridgeEvent::ResourceCreateFailed { .. }
            | ClusterBridgeEvent::ResourceWatchUpdated { .. } => {}
        }
    }

    pub fn cluster_display_name(&self, cluster_id: &str) -> String {
        self.clusters
            .iter()
            .find(|c| c.id == cluster_id)
            .and_then(|c| {
                c.alias
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string)
                    .or_else(|| Some(c.name.clone()))
            })
            .unwrap_or_else(|| cluster_id.to_string())
    }

    pub fn active_cluster(&self) -> Option<&ClusterInfo> {
        let id = self.active_cluster_id.as_deref()?;
        self.clusters.iter().find(|c| c.id == id)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabDropPosition {
    Before,
    After,
}

pub fn calculate_tab_drop_index(
    from_index: usize,
    hover_index: usize,
    position: TabDropPosition,
) -> usize {
    if from_index == hover_index {
        return from_index;
    }
    if from_index < hover_index {
        match position {
            TabDropPosition::Before => hover_index.saturating_sub(1),
            TabDropPosition::After => hover_index,
        }
    } else {
        match position {
            TabDropPosition::Before => hover_index,
            TabDropPosition::After => hover_index + 1,
        }
    }
}

pub fn resolve_tab_drop_target(
    from_index: usize,
    hover_index: usize,
    position: TabDropPosition,
    tab_count: usize,
) -> Option<(usize, TabDropPosition)> {
    if from_index >= tab_count || hover_index >= tab_count {
        return None;
    }
    let to_index = calculate_tab_drop_index(from_index, hover_index, position);
    if to_index == from_index || to_index >= tab_count {
        return None;
    }
    let (canonical_hover, canonical_pos) = match position {
        TabDropPosition::After if hover_index + 1 < tab_count => {
            (hover_index + 1, TabDropPosition::Before)
        }
        _ => (hover_index, position),
    };
    Some((canonical_hover, canonical_pos))
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClosedWorkspaceTabs {
    pub logs: Vec<LogsTabTarget>,
    pub edits: Vec<EditTabTarget>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ClusterTabsState {
    pub open_tabs: Vec<WorkspaceTab>,
    pub active_tab: Option<WorkspaceTab>,
}

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerKeyAction {
    Ignored,
    Updated,
    Closed,
    Selected(WorkspaceView),
}

#[derive(Debug, Clone)]
pub struct WorkspaceTabsState {
    by_cluster: HashMap<String, ClusterTabsState>,
    active_cluster_id: Option<String>,
    pub scroll_handle: ScrollHandle,
    pub pending_scroll_to_active: bool,
    pub picker_open: bool,
    pub picker_query: String,
    pub picker_selected_index: usize,
    pub drop_target: Option<(usize, TabDropPosition)>,
    pub dragging_index: Option<usize>,
}

impl Default for WorkspaceTabsState {
    fn default() -> Self {
        Self::new()
    }
}

impl WorkspaceTabsState {
    pub fn new() -> Self {
        Self {
            by_cluster: HashMap::new(),
            active_cluster_id: None,
            scroll_handle: ScrollHandle::new(),
            pending_scroll_to_active: false,
            picker_open: false,
            picker_query: String::new(),
            picker_selected_index: 0,
            drop_target: None,
            dragging_index: None,
        }
    }

    pub fn from_config(config: &OrbitConfig) -> Self {
        let mut state = Self::new();
        for (cluster_id, persisted) in config.workspace_tabs_map() {
            let mut seen = HashSet::new();
            let open_tabs: Vec<WorkspaceTab> = persisted
                .open_tabs
                .iter()
                .filter_map(|id| WorkspaceView::from_id(id))
                .filter(|view| seen.insert(*view))
                .map(WorkspaceTab::View)
                .collect();

            let active_tab = if open_tabs.is_empty() {
                None
            } else {
                persisted
                    .active_tab
                    .as_deref()
                    .and_then(WorkspaceView::from_id)
                    .map(WorkspaceTab::View)
                    .filter(|tab| open_tabs.contains(tab))
                    .or_else(|| open_tabs.first().cloned())
            };

            state.by_cluster.insert(
                cluster_id,
                ClusterTabsState {
                    open_tabs,
                    active_tab,
                },
            );
        }
        state
    }

    pub fn active_cluster_id(&self) -> Option<&str> {
        self.active_cluster_id.as_deref()
    }

    pub fn open_tabs(&self) -> &[WorkspaceTab] {
        self.active_cluster_id
            .as_deref()
            .and_then(|id| self.by_cluster.get(id))
            .map(|c| c.open_tabs.as_slice())
            .unwrap_or(&[])
    }

    pub fn open_views(&self) -> Vec<WorkspaceView> {
        self.open_tabs()
            .iter()
            .filter_map(WorkspaceTab::as_view)
            .collect()
    }

    pub fn active_tab(&self) -> Option<WorkspaceTab> {
        self.active_cluster_id
            .as_deref()
            .and_then(|id| self.by_cluster.get(id))
            .and_then(|c| c.active_tab.clone())
    }

    pub fn active_view(&self) -> Option<WorkspaceView> {
        self.active_tab().and_then(|t| t.as_view())
    }

    pub fn is_bar_visible(&self, has_active_cluster: bool) -> bool {
        has_active_cluster && !self.open_tabs().is_empty()
    }

    pub fn activate_cluster(&mut self, cluster_id: &str) -> Option<WorkspaceView> {
        self.active_cluster_id = Some(cluster_id.to_string());
        self.close_picker();
        self.drop_target = None;
        self.dragging_index = None;
        let entry = self
            .by_cluster
            .entry(cluster_id.to_string())
            .or_insert_with(|| ClusterTabsState {
                open_tabs: vec![WorkspaceTab::View(WorkspaceView::Overview)],
                active_tab: Some(WorkspaceTab::View(WorkspaceView::Overview)),
            });
        self.pending_scroll_to_active = entry.active_tab.is_some();
        entry.active_tab.as_ref().and_then(WorkspaceTab::as_view)
    }

    pub fn clear_active_cluster(&mut self) {
        self.active_cluster_id = None;
        self.close_picker();
        self.drop_target = None;
        self.dragging_index = None;
    }

    pub fn strip_logs_tabs(&mut self) {
        self.strip_ephemeral_tabs();
    }

    pub fn strip_ephemeral_tabs(&mut self) {
        for cluster in self.by_cluster.values_mut() {
            cluster.open_tabs.retain(|t| !t.is_ephemeral());
            if cluster.active_tab.as_ref().is_some_and(WorkspaceTab::is_ephemeral) {
                cluster.active_tab = cluster.open_tabs.first().cloned();
            }
        }
    }

    fn current_cluster_mut(&mut self) -> Option<&mut ClusterTabsState> {
        let id = self.active_cluster_id.as_ref()?;
        Some(self.by_cluster.entry(id.clone()).or_default())
    }

    pub fn open_tab(&mut self, tab: impl Into<WorkspaceTab>) {
        let tab = tab.into();
        let Some(cluster) = self.current_cluster_mut() else {
            return;
        };
        if !cluster.open_tabs.contains(&tab) {
            cluster.open_tabs.push(tab.clone());
        }
        cluster.active_tab = Some(tab);
        self.pending_scroll_to_active = true;
    }

    pub fn open_logs_tab(&mut self, target: LogsTabTarget) -> bool {
        let tab = WorkspaceTab::Logs(target);
        let Some(cluster) = self.current_cluster_mut() else {
            return false;
        };
        let is_new = !cluster.open_tabs.contains(&tab);
        if is_new {
            cluster.open_tabs.push(tab.clone());
        }
        cluster.active_tab = Some(tab);
        self.pending_scroll_to_active = true;
        is_new
    }

    pub fn open_edit_tab(&mut self, target: EditTabTarget) -> bool {
        let tab = WorkspaceTab::Edit(target);
        let Some(cluster) = self.current_cluster_mut() else {
            return false;
        };
        let is_new = !cluster.open_tabs.contains(&tab);
        if is_new {
            cluster.open_tabs.push(tab.clone());
        }
        cluster.active_tab = Some(tab);
        self.pending_scroll_to_active = true;
        is_new
    }

    pub fn replace_edit_tab(&mut self, from: &EditTabTarget, to: EditTabTarget) {
        let from_tab = WorkspaceTab::Edit(from.clone());
        let to_tab = WorkspaceTab::Edit(to);
        let Some(cluster) = self.current_cluster_mut() else {
            return;
        };
        let to_already_open = cluster.open_tabs.contains(&to_tab);
        if let Some(from_idx) = cluster.open_tabs.iter().position(|t| t == &from_tab) {
            if to_already_open {
                cluster.open_tabs.remove(from_idx);
            } else {
                cluster.open_tabs[from_idx] = to_tab.clone();
            }
        } else if !to_already_open {
            cluster.open_tabs.push(to_tab.clone());
        }
        if cluster.active_tab.as_ref() == Some(&from_tab) {
            cluster.active_tab = Some(to_tab);
            self.pending_scroll_to_active = true;
        }
    }

    pub fn tabs_closed_by_close_others(&self, keep: &WorkspaceTab) -> Vec<EditTabTarget> {
        if !self.open_tabs().contains(keep) {
            return Vec::new();
        }
        self.open_tabs()
            .iter()
            .filter(|t| *t != keep)
            .filter_map(|t| t.as_edit().cloned())
            .collect()
    }

    pub fn tabs_closed_by_close_right(&self, anchor: &WorkspaceTab) -> Vec<EditTabTarget> {
        let tabs = self.open_tabs();
        let Some(idx) = tabs.iter().position(|t| t == anchor) else {
            return Vec::new();
        };
        tabs[(idx + 1)..]
            .iter()
            .filter_map(|t| t.as_edit().cloned())
            .collect()
    }

    pub fn all_open_edit_tabs(&self) -> Vec<EditTabTarget> {
        self.open_tabs()
            .iter()
            .filter_map(|t| t.as_edit().cloned())
            .collect()
    }

    pub fn set_active_tab(&mut self, tab: impl Into<WorkspaceTab>) {
        self.open_tab(tab);
    }

    pub fn activate_next_tab(&mut self) {
        let Some(cluster) = self.current_cluster_mut() else {
            return;
        };
        if cluster.open_tabs.is_empty() {
            return;
        }
        let next_idx = match cluster
            .active_tab
            .as_ref()
            .and_then(|active| cluster.open_tabs.iter().position(|t| t == active))
        {
            Some(idx) => (idx + 1) % cluster.open_tabs.len(),
            None => 0,
        };
        cluster.active_tab = Some(cluster.open_tabs[next_idx].clone());
        self.pending_scroll_to_active = true;
    }

    pub fn activate_prev_tab(&mut self) {
        let Some(cluster) = self.current_cluster_mut() else {
            return;
        };
        if cluster.open_tabs.is_empty() {
            return;
        }
        let prev_idx = match cluster
            .active_tab
            .as_ref()
            .and_then(|active| cluster.open_tabs.iter().position(|t| t == active))
        {
            Some(idx) => {
                if idx == 0 {
                    cluster.open_tabs.len() - 1
                } else {
                    idx - 1
                }
            }
            None => 0,
        };
        cluster.active_tab = Some(cluster.open_tabs[prev_idx].clone());
        self.pending_scroll_to_active = true;
    }

    pub fn close_tab(&mut self, tab: impl Into<WorkspaceTab>) -> ClosedWorkspaceTabs {
        let tab = tab.into();
        let Some(cluster) = self.current_cluster_mut() else {
            return ClosedWorkspaceTabs::default();
        };
        let Some(idx) = cluster.open_tabs.iter().position(|t| *t == tab) else {
            return ClosedWorkspaceTabs::default();
        };
        let removed = cluster.open_tabs.remove(idx);
        if cluster.active_tab.as_ref() == Some(&removed) {
            if cluster.open_tabs.is_empty() {
                cluster.active_tab = None;
            } else if idx < cluster.open_tabs.len() {
                cluster.active_tab = Some(cluster.open_tabs[idx].clone());
            } else {
                cluster.active_tab = Some(cluster.open_tabs[idx - 1].clone());
            }
            self.pending_scroll_to_active = cluster.active_tab.is_some();
        }
        let mut closed = ClosedWorkspaceTabs::default();
        match removed {
            WorkspaceTab::Logs(target) => closed.logs.push(target),
            WorkspaceTab::Edit(target) => closed.edits.push(target),
            WorkspaceTab::View(_) => {}
        }
        closed
    }

    pub fn close_active_tab(&mut self) -> ClosedWorkspaceTabs {
        if let Some(active) = self.active_tab() {
            self.close_tab(active)
        } else {
            ClosedWorkspaceTabs::default()
        }
    }

    pub fn close_other_tabs(&mut self, tab: impl Into<WorkspaceTab>) -> ClosedWorkspaceTabs {
        let tab = tab.into();
        let Some(cluster) = self.current_cluster_mut() else {
            return ClosedWorkspaceTabs::default();
        };
        if !cluster.open_tabs.contains(&tab) {
            return ClosedWorkspaceTabs::default();
        }
        let mut closed = ClosedWorkspaceTabs::default();
        for existing in &cluster.open_tabs {
            if *existing != tab {
                match existing {
                    WorkspaceTab::Logs(target) => closed.logs.push(target.clone()),
                    WorkspaceTab::Edit(target) => closed.edits.push(target.clone()),
                    WorkspaceTab::View(_) => {}
                }
            }
        }
        cluster.open_tabs = vec![tab.clone()];
        cluster.active_tab = Some(tab);
        self.pending_scroll_to_active = true;
        closed
    }

    pub fn close_tabs_to_right(&mut self, tab: impl Into<WorkspaceTab>) -> ClosedWorkspaceTabs {
        let tab = tab.into();
        let Some(cluster) = self.current_cluster_mut() else {
            return ClosedWorkspaceTabs::default();
        };
        let Some(idx) = cluster.open_tabs.iter().position(|t| *t == tab) else {
            return ClosedWorkspaceTabs::default();
        };
        let mut closed = ClosedWorkspaceTabs::default();
        for removed in cluster.open_tabs.drain((idx + 1)..) {
            match removed {
                WorkspaceTab::Logs(target) => closed.logs.push(target),
                WorkspaceTab::Edit(target) => closed.edits.push(target),
                WorkspaceTab::View(_) => {}
            }
        }
        if let Some(active) = &cluster.active_tab
            && !cluster.open_tabs.contains(active)
        {
            cluster.active_tab = Some(tab);
            self.pending_scroll_to_active = true;
        }
        closed
    }

    pub fn close_all_tabs(&mut self) -> ClosedWorkspaceTabs {
        let Some(cluster) = self.current_cluster_mut() else {
            return ClosedWorkspaceTabs::default();
        };
        let mut closed = ClosedWorkspaceTabs::default();
        for removed in cluster.open_tabs.drain(..) {
            match removed {
                WorkspaceTab::Logs(target) => closed.logs.push(target),
                WorkspaceTab::Edit(target) => closed.edits.push(target),
                WorkspaceTab::View(_) => {}
            }
        }
        cluster.active_tab = None;
        closed
    }

    pub fn reorder_tab(&mut self, from_index: usize, to_index: usize) {
        let Some(cluster) = self.current_cluster_mut() else {
            return;
        };
        let len = cluster.open_tabs.len();
        if from_index >= len || to_index >= len || from_index == to_index {
            return;
        }
        let moved = cluster.open_tabs.remove(from_index);
        cluster.open_tabs.insert(to_index, moved);
    }

    pub fn update_drop_target(&mut self, hover_index: usize, position: TabDropPosition) -> bool {
        let tab_count = self.open_tabs().len();
        let next = self
            .dragging_index
            .and_then(|from| resolve_tab_drop_target(from, hover_index, position, tab_count));
        if self.drop_target != next {
            self.drop_target = next;
            true
        } else {
            false
        }
    }

    pub fn clear_drop_target(&mut self) -> bool {
        self.drop_target.take().is_some()
    }

    pub fn clear_drag_state(&mut self) -> bool {
        let had_drag = self.dragging_index.take().is_some();
        let had_drop = self.drop_target.take().is_some();
        had_drag || had_drop
    }

    pub fn apply_drop(
        &mut self,
        from_index: usize,
        fallback_hover_index: usize,
        fallback_position: TabDropPosition,
    ) -> bool {
        let (hover_idx, pos) = self
            .drop_target
            .unwrap_or((fallback_hover_index, fallback_position));
        self.clear_drag_state();
        let tab_count = self.open_tabs().len();
        let Some((resolved_hover, resolved_pos)) =
            resolve_tab_drop_target(from_index, hover_idx, pos, tab_count)
        else {
            return false;
        };
        let to_index = calculate_tab_drop_index(from_index, resolved_hover, resolved_pos);
        self.reorder_tab(from_index, to_index);
        true
    }

    pub fn move_tab_left(&mut self, tab: impl Into<WorkspaceTab>) {
        let tab = tab.into();
        let Some(cluster) = self.current_cluster_mut() else {
            return;
        };
        if let Some(idx) = cluster.open_tabs.iter().position(|t| *t == tab)
            && idx > 0
        {
            cluster.open_tabs.swap(idx, idx - 1);
        }
    }

    pub fn move_tab_right(&mut self, tab: impl Into<WorkspaceTab>) {
        let tab = tab.into();
        let Some(cluster) = self.current_cluster_mut() else {
            return;
        };
        if let Some(idx) = cluster.open_tabs.iter().position(|t| *t == tab)
            && idx + 1 < cluster.open_tabs.len()
        {
            cluster.open_tabs.swap(idx, idx + 1);
        }
    }

    pub fn open_picker(&mut self) {
        self.picker_open = true;
        self.picker_query.clear();
        self.picker_selected_index = 0;
    }

    pub fn close_picker(&mut self) {
        self.picker_open = false;
        self.picker_query.clear();
        self.picker_selected_index = 0;
    }

    pub fn clear_picker_query(&mut self) {
        self.picker_query.clear();
        self.picker_selected_index = 0;
    }

    pub fn set_picker_query(&mut self, query: String) {
        self.picker_query = query;
        self.picker_selected_index = 0;
    }

    pub fn move_picker_selection(&mut self, delta: isize) {
        let len = self.filtered_picker_views().len();
        if len == 0 {
            self.picker_selected_index = 0;
            return;
        }
        let current = self.picker_selected_index.min(len - 1) as isize;
        self.picker_selected_index = (current + delta).rem_euclid(len as isize) as usize;
    }

    pub fn confirm_picker_selection(&mut self) -> Option<WorkspaceView> {
        let filtered = self.filtered_picker_views();
        let selected = filtered
            .get(self.picker_selected_index)
            .copied()
            .or_else(|| filtered.first().copied());
        if selected.is_some() {
            self.close_picker();
        }
        selected
    }

    pub fn toggle_picker(&mut self) {
        if self.picker_open {
            self.close_picker();
        } else {
            self.open_picker();
        }
    }

    #[cfg(test)]
    pub fn handle_picker_key(
        &mut self,
        key: &str,
        key_char: Option<&str>,
        has_shortcut_modifier: bool,
    ) -> PickerKeyAction {
        if !self.picker_open {
            return PickerKeyAction::Ignored;
        }
        let normalized_key = key.to_ascii_lowercase();
        if normalized_key == "escape" {
            self.close_picker();
            return PickerKeyAction::Closed;
        }
        if has_shortcut_modifier {
            return PickerKeyAction::Ignored;
        }
        match normalized_key.as_str() {
            "backspace" => {
                self.picker_query.pop();
                self.picker_selected_index = 0;
                PickerKeyAction::Updated
            }
            "down" => {
                self.move_picker_selection(1);
                PickerKeyAction::Updated
            }
            "up" => {
                self.move_picker_selection(-1);
                PickerKeyAction::Updated
            }
            "enter" | "return" => {
                if let Some(view) = self.confirm_picker_selection() {
                    PickerKeyAction::Selected(view)
                } else {
                    PickerKeyAction::Updated
                }
            }
            "space" => {
                self.picker_query.push(' ');
                self.picker_selected_index = 0;
                PickerKeyAction::Updated
            }
            _ => {
                if let Some(ch) = key_char {
                    if !ch.is_empty() && !ch.chars().any(char::is_control) {
                        self.picker_query.push_str(ch);
                        self.picker_selected_index = 0;
                        return PickerKeyAction::Updated;
                    }
                }
                if key.chars().count() == 1 && !key.chars().any(char::is_control) {
                    self.picker_query.push_str(key);
                    self.picker_selected_index = 0;
                    return PickerKeyAction::Updated;
                }
                PickerKeyAction::Ignored
            }
        }
    }

    #[cfg(test)]
    pub fn handle_picker_search_key(&mut self, key: &str, key_char: Option<&str>) -> bool {
        !matches!(
            self.handle_picker_key(key, key_char, false),
            PickerKeyAction::Ignored
        )
    }

    pub fn filtered_picker_views(&self) -> Vec<WorkspaceView> {
        let query = self.picker_query.trim().to_lowercase();
        let mut views = Vec::new();
        for category in SidebarCategory::ALL {
            if category == SidebarCategory::Clusters {
                continue;
            }
            views.extend_from_slice(category.nav_items());
        }
        views.push(WorkspaceView::Settings);

        if query.is_empty() {
            return views;
        }

        views
            .into_iter()
            .filter(|view| {
                view.label().to_lowercase().contains(&query)
                    || view.id().to_lowercase().contains(&query)
                    || view
                        .category()
                        .map(|cat| cat.label().to_lowercase().contains(&query))
                        .unwrap_or(false)
            })
            .collect()
    }

    pub fn persistence_command(&self) -> Option<ClusterBridgeCommand> {
        let cluster_id = self.active_cluster_id.as_ref()?;
        let cluster = self.by_cluster.get(cluster_id)?;
        Some(ClusterBridgeCommand::SaveWorkspaceTabs {
            cluster_id: cluster_id.clone(),
            open_tabs: cluster
                .open_tabs
                .iter()
                .filter_map(|t| t.as_view().map(|v| v.id().to_string()))
                .collect(),
            active_tab: cluster
                .active_tab
                .as_ref()
                .and_then(WorkspaceTab::as_view)
                .map(|v| v.id().to_string()),
        })
    }
}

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
}

impl WorkspaceResourcesState {
    pub fn from_config(config: &OrbitConfig) -> Self {
        Self {
            namespaces: NamespaceFilterState::from_config(config),
            ..Self::default()
        }
    }

    pub fn begin_watch_session(&mut self) -> u64 {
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
        self.list_views.reset_for_disconnected();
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
}

#[cfg(test)]
#[path = "tests/state.rs"]
mod tests;
