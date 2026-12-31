use std::sync::Arc;

use orbit_core::kubernetes::manager::KubeManager;
use tokio::sync::{RwLock, mpsc};

use super::*;
use crate::state::{ClusterBridgeCommand, ClusterBridgeEvent};

pub(crate) mod actions;
mod app_update;
pub(crate) mod cluster;
mod crds;
mod editing;
mod helm;
mod loaders_resources;
mod loaders_workloads;
pub(crate) mod streams;

#[cfg(test)]
pub async fn handle_bridge_command(
    cmd: ClusterBridgeCommand,
    manager: &Arc<RwLock<KubeManager>>,
    event_tx: &mpsc::UnboundedSender<ClusterBridgeEvent>,
) {
    let mut tracker = BridgeTaskTracker::default();
    handle_bridge_command_with_tracker(cmd, manager, event_tx, &mut tracker).await;
}

pub async fn handle_bridge_command_with_tracker(
    cmd: ClusterBridgeCommand,
    manager: &Arc<RwLock<KubeManager>>,
    event_tx: &mpsc::UnboundedSender<ClusterBridgeEvent>,
    tracker: &mut BridgeTaskTracker,
) {
    match cmd {
        cmd @ (ClusterBridgeCommand::LoadContexts
        | ClusterBridgeCommand::RefreshClusters
        | ClusterBridgeCommand::SwitchCluster { .. }
        | ClusterBridgeCommand::ReconnectActiveCluster { .. }
        | ClusterBridgeCommand::DisconnectCluster { .. }
        | ClusterBridgeCommand::SaveNamespaceSelection { .. }
        | ClusterBridgeCommand::SaveWorkspaceTabs { .. }
        | ClusterBridgeCommand::SaveTableConfig { .. }
        | ClusterBridgeCommand::SaveClusterTableFilters { .. }
        | ClusterBridgeCommand::SaveThemePreset { .. }
        | ClusterBridgeCommand::SaveThemeMode { .. }
        | ClusterBridgeCommand::SaveMaxLogFiles { .. }
        | ClusterBridgeCommand::SaveCustomKubeconfigPaths { .. }
        | ClusterBridgeCommand::SaveAutoCheckUpdates { .. }
        | ClusterBridgeCommand::SaveLaunchOnStartup { .. }
        | ClusterBridgeCommand::SaveCloseToTray { .. }
        | ClusterBridgeCommand::SaveDefaultTerminalShell { .. }
        | ClusterBridgeCommand::SaveMonoFontFamily { .. }
        | ClusterBridgeCommand::SaveNotificationPreferences { .. }
        | ClusterBridgeCommand::SaveProxySettings { .. }
        | ClusterBridgeCommand::SaveKeyboardShortcuts { .. }
        | ClusterBridgeCommand::SaveGlassPreferences { .. }
        | ClusterBridgeCommand::SaveMotionPreferences { .. }
        | ClusterBridgeCommand::SaveClusterCustomization { .. }
        | ClusterBridgeCommand::CheckAppUpdate { .. }
        | ClusterBridgeCommand::ApplyStagedUpdate { .. }
        | ClusterBridgeCommand::DismissBanner { .. }
        | ClusterBridgeCommand::SetLastSeenVersion { .. }
        | ClusterBridgeCommand::FetchReleaseNotes { .. }
        | ClusterBridgeCommand::AddCluster(_)
        | ClusterBridgeCommand::LoadClusterEditDetails { .. }
        | ClusterBridgeCommand::UpdateCluster(_)) => {
            let _ = cluster::handle(cmd, manager, event_tx, tracker).await;
        }
        cmd @ (ClusterBridgeCommand::LoadOverview { .. }
        | ClusterBridgeCommand::LoadOverviewTelemetry { .. }
        | ClusterBridgeCommand::LoadWorkloadsOverview { .. }
        | ClusterBridgeCommand::LoadNamespaces { .. }
        | ClusterBridgeCommand::LoadDeployments { .. }
        | ClusterBridgeCommand::LoadStatefulSets { .. }
        | ClusterBridgeCommand::LoadReplicaSets { .. }
        | ClusterBridgeCommand::LoadDaemonSets { .. }
        | ClusterBridgeCommand::LoadJobs { .. }
        | ClusterBridgeCommand::LoadCronJobs { .. }
        | ClusterBridgeCommand::LoadPods { .. }) => {
            let _ = loaders_workloads::handle(cmd, manager, event_tx, tracker).await;
        }
        cmd @ (ClusterBridgeCommand::LoadServices { .. }
        | ClusterBridgeCommand::LoadIngresses { .. }
        | ClusterBridgeCommand::LoadConfigMaps { .. }
        | ClusterBridgeCommand::LoadSecrets { .. }
        | ClusterBridgeCommand::LoadPersistentVolumes { .. }
        | ClusterBridgeCommand::LoadPersistentVolumeClaims { .. }
        | ClusterBridgeCommand::LoadStorageOverview { .. }
        | ClusterBridgeCommand::LoadNetworkPolicies { .. }
        | ClusterBridgeCommand::LoadPodSecurity { .. }
        | ClusterBridgeCommand::LoadHpas { .. }
        | ClusterBridgeCommand::LoadStorageClasses { .. }
        | ClusterBridgeCommand::LoadSecurityOverview { .. }
        | ClusterBridgeCommand::LoadAdmissionWebhooks { .. }
        | ClusterBridgeCommand::LoadServiceAccounts { .. }
        | ClusterBridgeCommand::LoadRoles { .. }
        | ClusterBridgeCommand::LoadRoleBindings { .. }
        | ClusterBridgeCommand::LoadClusterRoles { .. }
        | ClusterBridgeCommand::LoadClusterRoleBindings { .. }
        | ClusterBridgeCommand::LoadResourceQuotas { .. }
        | ClusterBridgeCommand::LoadNodes { .. }
        | ClusterBridgeCommand::LoadEvents { .. }
        | ClusterBridgeCommand::LoadResourceEvents { .. }
        | ClusterBridgeCommand::LoadResourceContext { .. }) => {
            let _ = loaders_resources::handle(cmd, manager, event_tx, tracker).await;
        }
        cmd @ (ClusterBridgeCommand::LoadCrds { .. }
        | ClusterBridgeCommand::LoadDynamicResources { .. }
        | ClusterBridgeCommand::LoadDynamicResourceYaml { .. }
        | ClusterBridgeCommand::LoadDynamicResourceForEdit { .. }
        | ClusterBridgeCommand::ApplyDynamicResource { .. }
        | ClusterBridgeCommand::DryRunApplyDynamicResource { .. }
        | ClusterBridgeCommand::DeleteDynamicResource { .. }) => {
            let _ = crds::handle(cmd, manager, event_tx, tracker).await;
        }
        cmd @ (ClusterBridgeCommand::LoadHelmReleases { .. }
        | ClusterBridgeCommand::LoadHelmReleaseDetail { .. }) => {
            let _ = helm::handle(cmd, manager, event_tx, tracker).await;
        }
        cmd @ (ClusterBridgeCommand::LoadResourceYaml { .. }
        | ClusterBridgeCommand::LoadResourceForEdit { .. }
        | ClusterBridgeCommand::ApplyResource { .. }
        | ClusterBridgeCommand::CreateResource { .. }
        | ClusterBridgeCommand::DryRunApplyResource { .. }
        | ClusterBridgeCommand::DryRunCreateResource { .. }) => {
            let _ = editing::handle(cmd, manager, event_tx, tracker).await;
        }
        cmd @ (ClusterBridgeCommand::ScaleWorkload { .. }
        | ClusterBridgeCommand::UpdateWorkloadImage { .. }
        | ClusterBridgeCommand::RestartWorkload { .. }
        | ClusterBridgeCommand::LoadRolloutHistory { .. }
        | ClusterBridgeCommand::SetDeploymentPaused { .. }
        | ClusterBridgeCommand::RollbackWorkload { .. }
        | ClusterBridgeCommand::RestartPod { .. }
        | ClusterBridgeCommand::TriggerCronJob { .. }
        | ClusterBridgeCommand::DeleteResource { .. }
        | ClusterBridgeCommand::ExecuteBulkWorkloadAction { .. }
        | ClusterBridgeCommand::CordonNode { .. }
        | ClusterBridgeCommand::UncordonNode { .. }
        | ClusterBridgeCommand::DrainNode { .. }
        | ClusterBridgeCommand::CancelNodeDrain { .. }) => {
            let _ = actions::handle(cmd, manager, event_tx, tracker).await;
        }
        cmd @ (ClusterBridgeCommand::StartLogStream { .. }
        | ClusterBridgeCommand::StopLogStream { .. }
        | ClusterBridgeCommand::LoadPortForwards { .. }
        | ClusterBridgeCommand::StartPortForward { .. }
        | ClusterBridgeCommand::StopPortForward { .. }
        | ClusterBridgeCommand::StopSelectedPortForwards { .. }
        | ClusterBridgeCommand::StopAllPortForwards { .. }
        | ClusterBridgeCommand::SyncActiveWatchers { .. }
        | ClusterBridgeCommand::OpenLocalTerminal { .. }
        | ClusterBridgeCommand::OpenPodTerminal { .. }
        | ClusterBridgeCommand::SendTerminalInput { .. }
        | ClusterBridgeCommand::ResizeTerminal { .. }
        | ClusterBridgeCommand::CloseTerminal { .. }) => {
            let _ = streams::handle(cmd, manager, event_tx, tracker).await;
        }
        ClusterBridgeCommand::Shutdown => {
            crate::bridge::shutdown_bridge_resources(manager, tracker).await;
        }
    }
}
