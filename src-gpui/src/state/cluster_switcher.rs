use std::collections::HashMap;

use orbit_core::kubernetes::models::{ClusterInfo, UserProfileInfo};

use super::*;

#[derive(Debug, Clone)]
pub struct ConnectedClusterMeta {
    pub k8s_version: Option<String>,
    pub profile: Option<UserProfileInfo>,
    pub last_active_seq: u64,
}

#[derive(Debug, Clone)]
pub struct ClusterSwitcherState {
    pub clusters: Vec<ClusterInfo>,
    pub active_cluster_id: Option<String>,
    pub active_profile: Option<UserProfileInfo>,
    pub connected_clusters: HashMap<String, ConnectedClusterMeta>,
    pub connection_state: ClusterConnectionState,
    pub switch_generation: u64,
    pub dropdown_open: bool,
    pub kubeconfig_error: Option<String>,
    pub error_banner_dismissed: bool,
    pub(crate) activity_seq: u64,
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
            connected_clusters: HashMap::new(),
            connection_state: ClusterConnectionState::Disconnected,
            switch_generation: 0,
            dropdown_open: false,
            kubeconfig_error: None,
            error_banner_dismissed: false,
            activity_seq: 0,
        }
    }

    fn next_activity_seq(&mut self) -> u64 {
        self.activity_seq = self.activity_seq.saturating_add(1);
        self.activity_seq
    }

    pub fn is_connected(&self, cluster_id: &str) -> bool {
        self.connected_clusters.contains_key(cluster_id)
    }

    pub fn connected_cluster_ids_mru(&self) -> Vec<String> {
        let mut entries: Vec<(&str, u64)> = self
            .connected_clusters
            .iter()
            .map(|(id, meta)| (id.as_str(), meta.last_active_seq))
            .collect();
        entries.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        entries.into_iter().map(|(id, _)| id.to_string()).collect()
    }

    pub fn record_connected_cluster(
        &mut self,
        cluster_id: &str,
        k8s_version: Option<String>,
        profile: Option<UserProfileInfo>,
    ) {
        let seq = self.next_activity_seq();
        self.connected_clusters.insert(
            cluster_id.to_string(),
            ConnectedClusterMeta {
                k8s_version,
                profile,
                last_active_seq: seq,
            },
        );
    }

    pub fn remove_connected_cluster(&mut self, cluster_id: &str) {
        self.connected_clusters.remove(cluster_id);
    }

    pub fn begin_instant_switch(&mut self, cluster_id: &str) -> Option<ClusterBridgeCommand> {
        if !self.connected_clusters.contains_key(cluster_id) {
            return None;
        }
        self.dropdown_open = false;
        let seq = self.next_activity_seq();
        let (k8s_version, profile) = {
            let meta = self.connected_clusters.get_mut(cluster_id)?;
            meta.last_active_seq = seq;
            (meta.k8s_version.clone(), meta.profile.clone())
        };
        let display_name = self.cluster_display_name(cluster_id);
        self.active_cluster_id = Some(cluster_id.to_string());
        if let Some(p) = profile {
            self.active_profile = Some(p);
        }
        self.connection_state = ClusterConnectionState::Connected {
            cluster_id: cluster_id.to_string(),
            display_name,
            k8s_version,
        };
        self.error_banner_dismissed = false;
        let generation = self.next_switch_generation();
        Some(ClusterBridgeCommand::SwitchCluster {
            cluster_id: cluster_id.to_string(),
            generation,
        })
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
        let active_id = self.active_cluster_id.clone().or_else(|| match &self.connection_state {
            ClusterConnectionState::Connecting { cluster_id, .. }
            | ClusterConnectionState::Unreachable { cluster_id, .. } => Some(cluster_id.clone()),
            ClusterConnectionState::Error { cluster_id, .. } => cluster_id.clone(),
            _ => None,
        })?;
        self.begin_disconnect_cluster(&active_id)
            .map(|(cmd, _)| cmd)
    }

    /// Disconnects a specific cluster.
    /// - If `cluster_id` is active and another connected cluster exists, transitions immediately
    ///   to the most recently active connected cluster and returns `(cmd, Some(next_cluster_id))`.
    /// - If `cluster_id` is active and is the last connected cluster, transitions to `Disconnected`.
    /// - If `cluster_id` is a background pooled cluster, removes it without touching active state
    ///   and emits `generation: 0` so active transition state is never disturbed.
    pub fn begin_disconnect_cluster(
        &mut self,
        cluster_id: &str,
    ) -> Option<(ClusterBridgeCommand, Option<String>)> {
        let is_active = self.active_cluster_id.as_deref() == Some(cluster_id)
            || matches!(
                &self.connection_state,
                ClusterConnectionState::Connecting { cluster_id: cid, .. }
                    | ClusterConnectionState::Unreachable { cluster_id: cid, .. }
                    if cid == cluster_id
            )
            || matches!(
                &self.connection_state,
                ClusterConnectionState::Error { cluster_id: Some(cid), .. }
                    if cid == cluster_id
            );

        self.dropdown_open = false;
        self.connected_clusters.remove(cluster_id);

        if !is_active {
            return Some((
                ClusterBridgeCommand::DisconnectCluster {
                    cluster_id: Some(cluster_id.to_string()),
                    generation: 0,
                },
                None,
            ));
        }

        let next_active = self.connected_cluster_ids_mru().into_iter().next();
        self.error_banner_dismissed = false;
        let generation = self.next_switch_generation();

        if let Some(ref next_id) = next_active {
            let meta = self.connected_clusters.get(next_id).cloned();
            let display_name = self.cluster_display_name(next_id);
            self.active_cluster_id = Some(next_id.clone());
            self.active_profile = meta.as_ref().and_then(|m| m.profile.clone());
            self.connection_state = ClusterConnectionState::Connected {
                cluster_id: next_id.clone(),
                display_name,
                k8s_version: meta.and_then(|m| m.k8s_version),
            };
        } else {
            self.active_cluster_id = None;
            self.active_profile = None;
            self.connection_state = ClusterConnectionState::Disconnected;
        }

        Some((
            ClusterBridgeCommand::DisconnectCluster {
                cluster_id: Some(cluster_id.to_string()),
                generation,
            },
            next_active,
        ))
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
            | ClusterBridgeEvent::ClusterUnreachable { generation, .. } => {
                *generation != self.switch_generation
            }
            ClusterBridgeEvent::ClusterDisconnected { generation, .. } => {
                // Background cluster disconnects use generation 0 and must always be applied.
                *generation != 0 && *generation != self.switch_generation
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
                evicted_cluster_id,
                ..
            } => {
                self.clusters = clusters;
                if let Some(evicted) = evicted_cluster_id {
                    self.connected_clusters.remove(&evicted);
                }
                self.record_connected_cluster(
                    &outcome.context_name,
                    outcome.k8s_version.clone(),
                    Some(profile.clone()),
                );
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
                self.connected_clusters.remove(&outcome.context_name);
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
            | ClusterBridgeEvent::HelmReleasesLoaded { .. }
            | ClusterBridgeEvent::HelmReleasesLoadFailed { .. }
            | ClusterBridgeEvent::HelmReleaseDetailLoaded { .. }
            | ClusterBridgeEvent::HelmReleaseDetailLoadFailed { .. }
            | ClusterBridgeEvent::DynamicResourcesLoaded { .. }
            | ClusterBridgeEvent::DynamicResourcesLoadFailed { .. }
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
            | ClusterBridgeEvent::ClusterRoleBindingsLoadFailed { .. }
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
                refreshed_background_clusters,
                removed_background_clusters,
                ..
            } => {
                self.clusters = clusters;
                if clear_kubeconfig_error {
                    self.kubeconfig_error = None;
                }
                for removed in removed_background_clusters {
                    self.connected_clusters.remove(&removed);
                }
                for refreshed in refreshed_background_clusters {
                    if !self
                        .clusters
                        .iter()
                        .any(|c| c.id == refreshed && c.status == "healthy")
                    {
                        self.connected_clusters.remove(&refreshed);
                    }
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
                            self.record_connected_cluster(
                                &outcome.context_name,
                                outcome.k8s_version.clone(),
                                profile.clone(),
                            );
                            self.connection_state = ClusterConnectionState::Connected {
                                cluster_id: outcome.context_name,
                                display_name,
                                k8s_version: outcome.k8s_version,
                            };
                        } else {
                            self.connected_clusters.remove(&outcome.context_name);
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
                        self.record_connected_cluster(
                            &outcome.context_name,
                            outcome.k8s_version.clone(),
                            profile.clone(),
                        );
                        self.connection_state = ClusterConnectionState::Connected {
                            cluster_id: outcome.context_name,
                            display_name,
                            k8s_version: outcome.k8s_version,
                        };
                    } else {
                        self.connected_clusters.remove(&outcome.context_name);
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
            ClusterBridgeEvent::ClusterDisconnected {
                generation: _,
                previous_cluster_id,
                next_active_cluster_id,
                next_active_profile,
                clusters,
            } => {
                self.clusters = clusters;
                if let Some(ref prev) = previous_cluster_id {
                    self.connected_clusters.remove(prev);
                }
                let is_background = previous_cluster_id.is_some()
                    && previous_cluster_id.as_deref() != self.active_cluster_id.as_deref()
                    && next_active_cluster_id.as_deref() == self.active_cluster_id.as_deref();
                if !is_background {
                    self.dropdown_open = false;
                    if let Some(next_id) = next_active_cluster_id {
                        let meta = self.connected_clusters.get(&next_id).cloned();
                        let display_name = self.cluster_display_name(&next_id);
                        self.active_cluster_id = Some(next_id.clone());
                        self.active_profile = next_active_profile
                            .or_else(|| meta.as_ref().and_then(|m| m.profile.clone()));
                        self.connection_state = ClusterConnectionState::Connected {
                            cluster_id: next_id,
                            display_name,
                            k8s_version: meta.and_then(|m| m.k8s_version),
                        };
                    } else {
                        self.active_cluster_id = None;
                        self.active_profile = None;
                        self.connection_state = ClusterConnectionState::Disconnected;
                    }
                }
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
                        self.record_connected_cluster(
                            &switch_outcome.context_name,
                            switch_outcome.k8s_version.clone(),
                            self.active_profile.clone(),
                        );
                        self.connection_state = ClusterConnectionState::Connected {
                            cluster_id: switch_outcome.context_name,
                            display_name,
                            k8s_version: switch_outcome.k8s_version,
                        };
                    } else {
                        self.connected_clusters.remove(&switch_outcome.context_name);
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
