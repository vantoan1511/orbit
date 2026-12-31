use orbit_core::helm::{HelmReleaseDetail, HelmReleaseSummary};
use orbit_core::kubernetes::crds::{CrdInfo, DynamicResourceItem, DynamicResourceSpec};
use orbit_core::kubernetes::kubeconfig_import::{
    AddClusterRequest, ClusterEditDetails, UpdateClusterOutcome, UpdateClusterRequest,
};
use orbit_core::kubernetes::logs::WorkloadPodTarget;
use orbit_core::kubernetes::manager::ClusterSwitchOutcome;
use orbit_core::kubernetes::models::{
    ClusterInfo, ClusterRoleBindingInfo, ClusterRoleInfo, ConfigMapInfo, CronJobInfo,
    DaemonSetInfo, DeploymentInfo, EventInfo, HpaInfo, IngressInfo, JobInfo, NamespaceInfo,
    NodeInfo, PersistentVolumeClaimInfo, PersistentVolumeInfo, PodInfo, PolicyInfo, ReplicaSetInfo,
    RoleBindingInfo, RoleInfo, SecretInfo, ServiceAccountInfo, ServiceInfo, StatefulSetInfo,
    StorageClassInfo, UserProfileInfo,
};
use orbit_core::kubernetes::overview::{ClusterOverviewSummary, ClusterTelemetry};
use orbit_core::kubernetes::port_forward::PersistedPortForward;
use orbit_core::kubernetes::storage_overview::StorageOverviewSnapshot;
use orbit_core::kubernetes::workloads_overview::WorkloadsOverviewSnapshot;

use super::*;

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
        generation: u64,
    },
    ReconnectActiveCluster {
        generation: u64,
    },
    DisconnectCluster {
        cluster_id: Option<String>,
        generation: u64,
    },
    RefreshClusters,
    LoadOverview {
        cluster_id: String,
        generation: u64,
    },
    LoadOverviewTelemetry {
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
    LoadServiceAccounts {
        cluster_id: String,
        generation: u64,
    },
    LoadRoles {
        cluster_id: String,
        generation: u64,
    },
    LoadRoleBindings {
        cluster_id: String,
        generation: u64,
    },
    LoadClusterRoles {
        cluster_id: String,
        generation: u64,
    },
    LoadClusterRoleBindings {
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
    LoadResourceEvents {
        cluster_id: String,
        generation: u64,
        namespace: Option<String>,
        object_name: Option<String>,
    },
    LoadResourceContext {
        cluster_id: String,
        generation: u64,
        kind: String,
        namespace: String,
        name: String,
    },
    LoadCrds {
        cluster_id: String,
        generation: u64,
        force_refresh: bool,
    },
    LoadHelmReleases {
        cluster_id: String,
        generation: u64,
        namespaces: Option<Vec<String>>,
    },
    LoadHelmReleaseDetail {
        cluster_id: String,
        generation: u64,
        namespace: String,
        name: String,
        revision: Option<i64>,
    },
    LoadDynamicResources {
        cluster_id: String,
        generation: u64,
        spec: DynamicResourceSpec,
    },
    LoadDynamicResourceYaml {
        cluster_id: String,
        generation: u64,
        spec: DynamicResourceSpec,
        namespace: Option<String>,
        name: String,
    },
    LoadDynamicResourceForEdit {
        cluster_id: String,
        request_id: u64,
        spec: DynamicResourceSpec,
        namespace: Option<String>,
        name: String,
    },
    ApplyDynamicResource {
        cluster_id: String,
        request_id: u64,
        spec: DynamicResourceSpec,
        namespace: Option<String>,
        name: String,
        raw_json: serde_json::Value,
    },
    DryRunApplyDynamicResource {
        cluster_id: String,
        request_id: u64,
        spec: DynamicResourceSpec,
        namespace: Option<String>,
        name: String,
        raw_json: serde_json::Value,
    },
    DeleteDynamicResource {
        cluster_id: String,
        spec: DynamicResourceSpec,
        namespace: Option<String>,
        name: String,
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
    DryRunApplyResource {
        cluster_id: String,
        request_id: u64,
        kind: String,
        namespace: Option<String>,
        name: String,
        raw_json: serde_json::Value,
    },
    DryRunCreateResource {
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
    SaveThemePreset {
        preset: String,
    },
    SaveThemeMode {
        mode: String,
    },
    SaveMaxLogFiles {
        max_log_files: usize,
    },
    SaveCustomKubeconfigPaths {
        paths: Vec<String>,
    },
    SaveAutoCheckUpdates {
        enabled: bool,
    },
    SaveLaunchOnStartup {
        enabled: bool,
    },
    SaveCloseToTray {
        enabled: bool,
    },
    SaveDefaultTerminalShell {
        shell: String,
    },
    SaveMonoFontFamily {
        font_family: String,
    },
    SaveNotificationPreferences {
        preferences: orbit_core::config::NotificationPreferences,
    },
    SaveProxySettings {
        settings: orbit_core::config::ProxySettings,
    },
    SaveKeyboardShortcuts {
        shortcuts: std::collections::HashMap<String, String>,
    },
    SaveGlassPreferences {
        preferences: orbit_core::config::GlassPreferences,
    },
    SaveMotionPreferences {
        preferences: orbit_core::config::MotionPreferences,
    },
    SaveClusterCustomization {
        cluster_id: String,
        customization: orbit_core::kubernetes::models::ClusterCustomization,
    },
    CheckAppUpdate {
        current_version: String,
        manual: bool,
    },
    ApplyStagedUpdate {
        staged: orbit_core::updater::StagedUpdate,
    },
    DismissBanner {
        banner_id: String,
    },
    SetLastSeenVersion {
        version: String,
    },
    FetchReleaseNotes {
        request_seq: u64,
        current_version: String,
        previous_version: Option<String>,
    },
    AddCluster(AddClusterRequest),
    LoadClusterEditDetails {
        cluster_id: String,
    },
    UpdateCluster(UpdateClusterRequest),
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
    LoadRolloutHistory {
        cluster_id: String,
        generation: u64,
        kind: String,
        namespace: String,
        name: String,
    },
    SetDeploymentPaused {
        cluster_id: String,
        namespace: String,
        name: String,
        paused: bool,
    },
    RollbackWorkload {
        cluster_id: String,
        kind: String,
        namespace: String,
        name: String,
        revision: i64,
        rollback_patch: serde_json::Value,
        change_cause: Option<String>,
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
    ExecuteBulkWorkloadAction {
        cluster_id: String,
        kind: String,
        action: BulkWorkloadActionKind,
        targets: Vec<BulkActionTarget>,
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
        since_seconds: Option<i64>,
        previous: bool,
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
    OpenLocalTerminal {
        session_id: String,
        shell: Option<String>,
        cols: u16,
        rows: u16,
    },
    OpenPodTerminal {
        cluster_id: String,
        session_id: String,
        namespace: String,
        pod: String,
        container: Option<String>,
        cols: u16,
        rows: u16,
    },
    SendTerminalInput {
        session_id: String,
        data: Vec<u8>,
    },
    ResizeTerminal {
        session_id: String,
        cols: u16,
        rows: u16,
    },
    CloseTerminal {
        session_id: String,
    },
    Shutdown,
    CordonNode {
        cluster_id: String,
        name: String,
    },
    UncordonNode {
        cluster_id: String,
        name: String,
    },
    DrainNode {
        cluster_id: String,
        drain_id: u64,
        name: String,
        options: orbit_core::kubernetes::nodes::NodeDrainOptions,
    },
    CancelNodeDrain {
        drain_id: u64,
    },
}

impl ClusterBridgeCommand {
    pub fn mutation_cluster_id(&self) -> Option<&str> {
        match self {
            Self::DeleteResource { cluster_id, .. }
            | Self::DeleteDynamicResource { cluster_id, .. }
            | Self::ScaleWorkload { cluster_id, .. }
            | Self::UpdateWorkloadImage { cluster_id, .. }
            | Self::RestartWorkload { cluster_id, .. }
            | Self::SetDeploymentPaused { cluster_id, .. }
            | Self::RollbackWorkload { cluster_id, .. }
            | Self::RestartPod { cluster_id, .. }
            | Self::TriggerCronJob { cluster_id, .. }
            | Self::ExecuteBulkWorkloadAction { cluster_id, .. }
            | Self::ApplyResource { cluster_id, .. }
            | Self::ApplyDynamicResource { cluster_id, .. }
            | Self::CreateResource { cluster_id, .. }
            | Self::CordonNode { cluster_id, .. }
            | Self::UncordonNode { cluster_id, .. }
            | Self::DrainNode { cluster_id, .. }
            | Self::OpenPodTerminal { cluster_id, .. } => Some(cluster_id.as_str()),
            Self::LoadContexts
            | Self::SwitchCluster { .. }
            | Self::ReconnectActiveCluster { .. }
            | Self::DisconnectCluster { .. }
            | Self::RefreshClusters
            | Self::LoadOverview { .. }
            | Self::LoadOverviewTelemetry { .. }
            | Self::LoadWorkloadsOverview { .. }
            | Self::LoadNamespaces { .. }
            | Self::LoadDeployments { .. }
            | Self::LoadStatefulSets { .. }
            | Self::LoadDaemonSets { .. }
            | Self::LoadReplicaSets { .. }
            | Self::LoadJobs { .. }
            | Self::LoadCronJobs { .. }
            | Self::LoadPods { .. }
            | Self::LoadServices { .. }
            | Self::LoadIngresses { .. }
            | Self::LoadConfigMaps { .. }
            | Self::LoadSecrets { .. }
            | Self::LoadPersistentVolumes { .. }
            | Self::LoadPersistentVolumeClaims { .. }
            | Self::LoadStorageOverview { .. }
            | Self::LoadNetworkPolicies { .. }
            | Self::LoadPodSecurity { .. }
            | Self::LoadResourceQuotas { .. }
            | Self::LoadHpas { .. }
            | Self::LoadStorageClasses { .. }
            | Self::LoadSecurityOverview { .. }
            | Self::LoadAdmissionWebhooks { .. }
            | Self::LoadServiceAccounts { .. }
            | Self::LoadRoles { .. }
            | Self::LoadRoleBindings { .. }
            | Self::LoadClusterRoles { .. }
            | Self::LoadClusterRoleBindings { .. }
            | Self::LoadNodes { .. }
            | Self::LoadEvents { .. }
            | Self::LoadResourceEvents { .. }
            | Self::LoadResourceContext { .. }
            | Self::LoadCrds { .. }
            | Self::LoadHelmReleases { .. }
            | Self::LoadHelmReleaseDetail { .. }
            | Self::LoadDynamicResources { .. }
            | Self::LoadDynamicResourceYaml { .. }
            | Self::LoadDynamicResourceForEdit { .. }
            | Self::LoadResourceYaml { .. }
            | Self::LoadRolloutHistory { .. }
            | Self::LoadResourceForEdit { .. }
            | Self::DryRunApplyResource { .. }
            | Self::DryRunCreateResource { .. }
            | Self::DryRunApplyDynamicResource { .. }
            | Self::SaveNamespaceSelection { .. }
            | Self::SaveWorkspaceTabs { .. }
            | Self::SaveTableConfig { .. }
            | Self::SaveClusterTableFilters { .. }
            | Self::SaveThemePreset { .. }
            | Self::SaveThemeMode { .. }
            | Self::SaveMaxLogFiles { .. }
            | Self::SaveCustomKubeconfigPaths { .. }
            | Self::SaveAutoCheckUpdates { .. }
            | Self::SaveLaunchOnStartup { .. }
            | Self::SaveCloseToTray { .. }
            | Self::SaveDefaultTerminalShell { .. }
            | Self::SaveMonoFontFamily { .. }
            | Self::SaveNotificationPreferences { .. }
            | Self::SaveProxySettings { .. }
            | Self::SaveKeyboardShortcuts { .. }
            | Self::SaveGlassPreferences { .. }
            | Self::SaveMotionPreferences { .. }
            | Self::SaveClusterCustomization { .. }
            | Self::CheckAppUpdate { .. }
            | Self::ApplyStagedUpdate { .. }
            | Self::DismissBanner { .. }
            | Self::SetLastSeenVersion { .. }
            | Self::FetchReleaseNotes { .. }
            | Self::AddCluster(_)
            | Self::LoadClusterEditDetails { .. }
            | Self::UpdateCluster(_)
            | Self::StartLogStream { .. }
            | Self::StopLogStream { .. }
            | Self::LoadPortForwards { .. }
            | Self::StartPortForward { .. }
            | Self::StopPortForward { .. }
            | Self::StopSelectedPortForwards { .. }
            | Self::StopAllPortForwards { .. }
            | Self::SyncActiveWatchers { .. }
            | Self::OpenLocalTerminal { .. }
            | Self::SendTerminalInput { .. }
            | Self::ResizeTerminal { .. }
            | Self::CloseTerminal { .. }
            | Self::CancelNodeDrain { .. }
            | Self::Shutdown => None,
        }
    }

    pub fn is_cluster_mutation(&self) -> bool {
        self.mutation_cluster_id().is_some()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkloadActionKind {
    Scale,
    UpdateImage,
    Restart,
    RestartPod,
    TriggerCronJob,
    Delete,
    PauseRollout,
    ResumeRollout,
    Rollback,
    CordonNode,
    UncordonNode,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BulkActionTarget {
    pub kind: Option<String>,
    pub namespace: Option<String>,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BulkWorkloadActionKind {
    Redeploy,
    RestartPod,
    Scale { replicas: i32 },
    Delete,
}

impl BulkWorkloadActionKind {
    pub fn verb_past(self, kind: &str) -> &'static str {
        match self {
            Self::Redeploy => "Redeployed",
            Self::RestartPod => "Restarted",
            Self::Scale { .. } => "Scaled",
            Self::Delete if kind.eq_ignore_ascii_case("Pod") => "Terminated",
            Self::Delete => "Deleted",
        }
    }

    pub fn label(self, kind: &str) -> &'static str {
        match self {
            Self::Redeploy => "Redeploy",
            Self::RestartPod => "Restart",
            Self::Scale { .. } => "Scale",
            Self::Delete if kind.eq_ignore_ascii_case("Pod") => "Terminate",
            Self::Delete => "Delete",
        }
    }
}

pub fn format_bulk_action_summary(
    action: BulkWorkloadActionKind,
    kind: &str,
    succeeded: usize,
    failed: usize,
    first_error: Option<&str>,
) -> (String, String) {
    let past = action.verb_past(kind);
    let label = action.label(kind);
    let scale_suffix = match action {
        BulkWorkloadActionKind::Scale { replicas } => format!(" to {replicas} replica(s)"),
        _ => String::new(),
    };

    if failed == 0 {
        let title = format!("{past} {succeeded} {kind}(s)");
        let message = format!("{past} {succeeded} {kind}(s){scale_suffix}.");
        (title, message)
    } else if succeeded > 0 {
        let title = format!("Bulk {label} partially failed");
        let detail = first_error
            .map(|err| format!(" First error: {err}"))
            .unwrap_or_default();
        let message =
            format!("{past} {succeeded} {kind}(s){scale_suffix}, {failed} failed.{detail}");
        (title, message)
    } else {
        let title = format!("Bulk {label} failed");
        let detail = first_error
            .map(|err| format!(": {err}"))
            .unwrap_or_default();
        let message = format!(
            "Failed to {} {failed} {kind}(s){detail}",
            label.to_lowercase()
        );
        (title, message)
    }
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
        generation: u64,
        outcome: ClusterSwitchOutcome,
        clusters: Vec<ClusterInfo>,
        profile: UserProfileInfo,
        reused_connection: bool,
        evicted_cluster_id: Option<String>,
    },
    ClusterUnreachable {
        generation: u64,
        outcome: ClusterSwitchOutcome,
        clusters: Vec<ClusterInfo>,
        profile: UserProfileInfo,
    },
    ConnectionError {
        generation: u64,
        cluster_id: Option<String>,
        message: String,
        clusters: Vec<ClusterInfo>,
    },
    ClusterDisconnected {
        generation: u64,
        previous_cluster_id: Option<String>,
        next_active_cluster_id: Option<String>,
        next_active_profile: Option<UserProfileInfo>,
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
    OverviewTelemetryLoaded {
        cluster_id: String,
        generation: u64,
        telemetry: ClusterTelemetry,
    },
    OverviewTelemetryLoadFailed {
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
    ServiceAccountsLoaded {
        cluster_id: String,
        generation: u64,
        service_accounts: Vec<ServiceAccountInfo>,
    },
    ServiceAccountsLoadFailed {
        cluster_id: String,
        generation: u64,
        message: String,
    },
    RolesLoaded {
        cluster_id: String,
        generation: u64,
        roles: Vec<RoleInfo>,
    },
    RolesLoadFailed {
        cluster_id: String,
        generation: u64,
        message: String,
    },
    RoleBindingsLoaded {
        cluster_id: String,
        generation: u64,
        role_bindings: Vec<RoleBindingInfo>,
    },
    RoleBindingsLoadFailed {
        cluster_id: String,
        generation: u64,
        message: String,
    },
    ClusterRolesLoaded {
        cluster_id: String,
        generation: u64,
        cluster_roles: Vec<ClusterRoleInfo>,
    },
    ClusterRolesLoadFailed {
        cluster_id: String,
        generation: u64,
        message: String,
    },
    ClusterRoleBindingsLoaded {
        cluster_id: String,
        generation: u64,
        cluster_role_bindings: Vec<ClusterRoleBindingInfo>,
    },
    ClusterRoleBindingsLoadFailed {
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
    ResourceEventsLoaded {
        cluster_id: String,
        generation: u64,
        events: Vec<EventInfo>,
    },
    ResourceEventsLoadFailed {
        cluster_id: String,
        generation: u64,
        message: String,
    },
    ResourceContextLoaded {
        cluster_id: String,
        generation: u64,
        kind: String,
        namespace: String,
        name: String,
        snapshot: orbit_core::kubernetes::diagnostics::ResourceContextSnapshot,
    },
    ResourceContextLoadFailed {
        cluster_id: String,
        generation: u64,
        kind: String,
        namespace: String,
        name: String,
        message: String,
    },
    CrdsLoaded {
        cluster_id: String,
        generation: u64,
        crds: Vec<CrdInfo>,
    },
    CrdsLoadFailed {
        cluster_id: String,
        generation: u64,
        forbidden: bool,
        message: String,
    },
    HelmReleasesLoaded {
        cluster_id: String,
        generation: u64,
        releases: Vec<HelmReleaseSummary>,
    },
    HelmReleasesLoadFailed {
        cluster_id: String,
        generation: u64,
        forbidden: bool,
        message: String,
    },
    HelmReleaseDetailLoaded {
        cluster_id: String,
        generation: u64,
        detail: HelmReleaseDetail,
    },
    HelmReleaseDetailLoadFailed {
        cluster_id: String,
        generation: u64,
        namespace: String,
        name: String,
        revision: Option<i64>,
        forbidden: bool,
        message: String,
    },
    DynamicResourcesLoaded {
        cluster_id: String,
        generation: u64,
        spec: DynamicResourceSpec,
        items: Vec<DynamicResourceItem>,
    },
    DynamicResourcesLoadFailed {
        cluster_id: String,
        generation: u64,
        spec: DynamicResourceSpec,
        forbidden: bool,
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
    DryRunPreviewReady {
        cluster_id: String,
        request_id: u64,
        kind: String,
        namespace: Option<String>,
        name: String,
        diff: orbit_core::kubernetes::yaml_diff::YamlDiff,
    },
    DryRunPreviewFailed {
        cluster_id: String,
        request_id: u64,
        kind: String,
        namespace: Option<String>,
        name: String,
        message: String,
        is_conflict: bool,
    },
    SettingsSaved {
        target: SettingsSaveTarget,
    },
    AutostartStatusUpdated {
        status: orbit_core::autostart::AutostartStatusSnapshot,
    },
    SettingsSaveFailed {
        target: SettingsSaveTarget,
        message: String,
    },
    ClusterAdded {
        added_contexts: Vec<String>,
        clusters: Vec<ClusterInfo>,
        switch_outcome: Option<ClusterSwitchOutcome>,
        profile: Option<UserProfileInfo>,
    },
    KubeconfigLiveSynced {
        clusters: Vec<ClusterInfo>,
        active_context_name: Option<String>,
        active_refresh: Option<ClusterSwitchOutcome>,
        refresh_error: Option<String>,
        profile: Option<UserProfileInfo>,
        active_context_removed: bool,
        clear_kubeconfig_error: bool,
        refreshed_background_clusters: Vec<String>,
        removed_background_clusters: Vec<String>,
    },
    AddClusterFailed {
        message: String,
    },
    ClusterEditDetailsLoaded {
        details: ClusterEditDetails,
    },
    ClusterEditDetailsFailed {
        cluster_id: String,
        message: String,
    },
    ClusterUpdated(UpdateClusterOutcome),
    ClusterUpdateFailed {
        cluster_id: String,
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
    NodeDrainProgress {
        cluster_id: String,
        drain_id: u64,
        node_name: String,
        update: orbit_core::kubernetes::nodes::DrainProgressUpdate,
    },
    NodeDrainFinished {
        cluster_id: String,
        drain_id: u64,
        report: orbit_core::kubernetes::nodes::DrainReport,
    },
    RolloutHistoryLoaded {
        cluster_id: String,
        generation: u64,
        kind: String,
        namespace: String,
        name: String,
        snapshot: orbit_core::kubernetes::rollouts::RolloutHistorySnapshot,
    },
    RolloutHistoryLoadFailed {
        cluster_id: String,
        generation: u64,
        kind: String,
        namespace: String,
        name: String,
        message: String,
    },
    BulkWorkloadActionCompleted {
        cluster_id: String,
        kind: String,
        action: BulkWorkloadActionKind,
        targets: Vec<BulkActionTarget>,
        failed_targets: Vec<BulkActionTarget>,
        succeeded: usize,
        failed: usize,
        first_error: Option<String>,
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
    LogStreamConnected {
        cluster_id: String,
        stream_id: u64,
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
    AppUpdateDownloading {
        version: String,
    },
    AppUpdateReady {
        staged: orbit_core::updater::StagedUpdate,
        manual: bool,
    },
    AppUpdateUpToDate {
        current_version: String,
        manual: bool,
    },
    AppUpdateCheckFailed {
        message: String,
        manual: bool,
    },
    AppUpdateApplied,
    AppUpdateApplyFailed {
        message: String,
        binary_replaced: bool,
    },
    ReleaseNotesLoaded {
        request_seq: u64,
        notes: Option<String>,
    },
    TerminalStarted {
        session_id: String,
        shell: String,
    },
    TerminalOutput {
        session_id: String,
        data: Vec<u8>,
    },
    TerminalClosed {
        session_id: String,
        exit_code: Option<i32>,
    },
    TerminalError {
        session_id: String,
        message: String,
    },
}
