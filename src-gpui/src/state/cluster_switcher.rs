use orbit_core::kubernetes::models::{ClusterInfo, UserProfileInfo};

use super::*;

#[derive(Debug, Clone)]
pub struct ClusterSwitcherState {
    pub clusters: Vec<ClusterInfo>,
    pub active_cluster_id: Option<String>,
    pub active_profile: Option<UserProfileInfo>,
    pub connection_state: ClusterConnectionState,
    pub switch_generation: u64,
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
            switch_generation: 0,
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
        let generation = self.next_switch_generation();
        Some(ClusterBridgeCommand::SwitchCluster {
            cluster_id: cluster_id.to_string(),
            generation,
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

        let generation = self.next_switch_generation();
        if self.active_cluster_id.is_some() {
            Some(ClusterBridgeCommand::ReconnectActiveCluster { generation })
        } else {
            Some(ClusterBridgeCommand::SwitchCluster {
                cluster_id: target_cluster_id,
                generation,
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
        let generation = self.next_switch_generation();
        Some(ClusterBridgeCommand::DisconnectCluster { generation })
    }

    fn next_switch_generation(&mut self) -> u64 {
        let mut next = self.switch_generation.wrapping_add(1);
        if next == 0 {
            next = 1;
        }
        self.switch_generation = next;
        next
    }

    /// Returns true if `event` is a cluster transition response whose generation
    /// does not match `self.switch_generation` and must be ignored.
    pub fn is_stale_transition_event(&self, event: &ClusterBridgeEvent) -> bool {
        match event {
            ClusterBridgeEvent::ClusterConnected { generation, .. }
            | ClusterBridgeEvent::ClusterUnreachable { generation, .. }
            | ClusterBridgeEvent::ClusterDisconnected { generation, .. } => {
                *generation != self.switch_generation
            }
            ClusterBridgeEvent::ConnectionError {
                generation,
                cluster_id,
                ..
            } => {
                // Unsolicited bridge startup errors (Tokio runtime / thread spawn failure)
                // carry generation 0 and no cluster_id so they are never dropped.
                if *generation == 0 && cluster_id.is_none() {
                    false
                } else {
                    *generation != self.switch_generation
                }
            }
            _ => false,
        }
    }

    pub fn dismiss_error_banner(&mut self) {
        self.error_banner_dismissed = true;
    }

    /// Applies `event` unless it is a stale transition event.
    /// Returns `false` when the event was rejected as stale; `true` otherwise.
    pub fn apply_event(&mut self, event: ClusterBridgeEvent) -> bool {
        if self.is_stale_transition_event(&event) {
            return false;
        }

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
                ..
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
                ..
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
                ..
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
            | ClusterBridgeEvent::OverviewTelemetryLoaded { .. }
            | ClusterBridgeEvent::OverviewTelemetryLoadFailed { .. }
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
            | ClusterBridgeEvent::CrdsLoaded { .. }
            | ClusterBridgeEvent::CrdsLoadFailed { .. }
            | ClusterBridgeEvent::DynamicResourcesLoaded { .. }
            | ClusterBridgeEvent::DynamicResourcesLoadFailed { .. }
            | ClusterBridgeEvent::AdmissionWebhooksLoaded { .. }
            | ClusterBridgeEvent::AdmissionWebhooksLoadFailed { .. }
            | ClusterBridgeEvent::ResourceQuotasLoaded { .. }
            | ClusterBridgeEvent::ResourceQuotasLoadFailed { .. }
            | ClusterBridgeEvent::NodesLoaded { .. }
            | ClusterBridgeEvent::NodesLoadFailed { .. }
            | ClusterBridgeEvent::EventsLoaded { .. }
            | ClusterBridgeEvent::EventsLoadFailed { .. }
            | ClusterBridgeEvent::ResourceEventsLoaded { .. }
            | ClusterBridgeEvent::ResourceEventsLoadFailed { .. }
            | ClusterBridgeEvent::ResourceContextLoaded { .. }
            | ClusterBridgeEvent::ResourceContextLoadFailed { .. }
            | ClusterBridgeEvent::ResourceYamlLoaded { .. }
            | ClusterBridgeEvent::ResourceYamlLoadFailed { .. }
            | ClusterBridgeEvent::WorkloadActionSucceeded { .. }
            | ClusterBridgeEvent::WorkloadActionFailed { .. }
            | ClusterBridgeEvent::RolloutHistoryLoaded { .. }
            | ClusterBridgeEvent::RolloutHistoryLoadFailed { .. }
            | ClusterBridgeEvent::BulkWorkloadActionCompleted { .. }
            | ClusterBridgeEvent::LogTargetsResolved { .. }
            | ClusterBridgeEvent::LogLinesReceived { .. }
            | ClusterBridgeEvent::LogLinesBatch { .. }
            | ClusterBridgeEvent::LogStreamStatus { .. }
            | ClusterBridgeEvent::LogStreamConnected { .. }
            | ClusterBridgeEvent::LogStreamEnded { .. } => {}
            ClusterBridgeEvent::KubeconfigLiveSynced {
                clusters,
                active_context_name,
                active_refresh,
                profile,
                clear_kubeconfig_error,
                ..
            } => {
                self.clusters = clusters;
                if clear_kubeconfig_error {
                    self.kubeconfig_error = None;
                }
                let active_matches = self.active_cluster_id.is_some()
                    && self.active_cluster_id.as_deref() == active_context_name.as_deref();
                if active_matches {
                    if let Some(outcome) = active_refresh {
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
                    } else if let Some(p) = profile {
                        self.active_profile = Some(p);
                    }
                }
            }
            ClusterBridgeEvent::ClusterAdded {
                clusters,
                switch_outcome,
                profile,
                ..
            } => {
                self.clusters = clusters;
                if let Some(outcome) = switch_outcome {
                    self.next_switch_generation();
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
            ClusterBridgeEvent::ClusterUpdated(outcome) => {
                self.clusters = outcome.clusters;
                if outcome.reconnected
                    && let Some(switch_outcome) = outcome.switch_outcome
                {
                    self.next_switch_generation();
                    self.active_cluster_id = Some(switch_outcome.context_name.clone());
                    let display_name = self.cluster_display_name(&switch_outcome.context_name);
                    if let Some(profile) = outcome.profile {
                        self.active_profile = Some(profile);
                    }
                    if switch_outcome.healthy {
                        self.connection_state = ClusterConnectionState::Connected {
                            cluster_id: switch_outcome.context_name,
                            display_name,
                            k8s_version: switch_outcome.k8s_version,
                        };
                    } else {
                        let server_url = self
                            .active_profile
                            .as_ref()
                            .and_then(|p| p.server_url.clone())
                            .or_else(|| {
                                self.clusters
                                    .iter()
                                    .find(|c| c.id == switch_outcome.context_name)
                                    .and_then(|c| c.server_url.clone())
                            });
                        self.connection_state = ClusterConnectionState::Unreachable {
                            cluster_id: switch_outcome.context_name,
                            display_name,
                            server_url,
                            error_message: switch_outcome
                                .error_message
                                .unwrap_or_else(|| "Cluster API server is unreachable".to_string()),
                        };
                    }
                    self.error_banner_dismissed = false;
                } else if self.active_cluster_id.as_deref() == Some(outcome.cluster_id.as_str()) {
                    if let Some(profile) = outcome.profile {
                        self.active_profile = Some(profile);
                    }
                    let display_name = self.cluster_display_name(&outcome.cluster_id);
                    match &mut self.connection_state {
                        ClusterConnectionState::Connected {
                            display_name: dn, ..
                        }
                        | ClusterConnectionState::Unreachable {
                            display_name: dn, ..
                        } => *dn = display_name,
                        ClusterConnectionState::Error {
                            display_name: dn, ..
                        } => *dn = Some(display_name),
                        _ => {}
                    }
                }
            }
            ClusterBridgeEvent::AddClusterFailed { .. }
            | ClusterBridgeEvent::ClusterEditDetailsLoaded { .. }
            | ClusterBridgeEvent::ClusterEditDetailsFailed { .. }
            | ClusterBridgeEvent::ClusterUpdateFailed { .. }
            | ClusterBridgeEvent::SettingsSaved { .. }
            | ClusterBridgeEvent::AutostartStatusUpdated { .. }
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
            | ClusterBridgeEvent::DryRunPreviewReady { .. }
            | ClusterBridgeEvent::DryRunPreviewFailed { .. }
            | ClusterBridgeEvent::ResourceWatchUpdated { .. }
            | ClusterBridgeEvent::AppUpdateDownloading { .. }
            | ClusterBridgeEvent::AppUpdateReady { .. }
            | ClusterBridgeEvent::AppUpdateUpToDate { .. }
            | ClusterBridgeEvent::AppUpdateCheckFailed { .. }
            | ClusterBridgeEvent::AppUpdateApplied
            | ClusterBridgeEvent::AppUpdateApplyFailed { .. }
            | ClusterBridgeEvent::ReleaseNotesLoaded { .. }
            | ClusterBridgeEvent::TerminalStarted { .. }
            | ClusterBridgeEvent::TerminalOutput { .. }
            | ClusterBridgeEvent::TerminalClosed { .. }
            | ClusterBridgeEvent::TerminalError { .. }
            | ClusterBridgeEvent::NodeDrainProgress { .. }
            | ClusterBridgeEvent::NodeDrainFinished { .. } => {}
        }
        true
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
