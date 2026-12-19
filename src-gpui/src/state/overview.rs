use orbit_core::kubernetes::overview::{ClusterOverviewSummary, ClusterTelemetry};

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OverviewLoadStatus {
    #[default]
    Idle,
    Loading,
    Loaded,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TopConsumerMetric {
    #[default]
    Cpu,
    Memory,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TopConsumerScope {
    #[default]
    Pods,
    Nodes,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClusterOverviewState {
    pub cluster_id: Option<String>,
    pub generation: u64,
    pub status: OverviewLoadStatus,
    pub summary: Option<ClusterOverviewSummary>,
    pub error_message: Option<String>,
    pub telemetry_generation: u64,
    pub telemetry_status: OverviewLoadStatus,
    pub telemetry: Option<ClusterTelemetry>,
    pub telemetry_error: Option<String>,
    pub telemetry_metric: TopConsumerMetric,
    pub telemetry_scope: TopConsumerScope,
}

impl ClusterOverviewState {
    pub fn begin_load_for_cluster(&mut self, cluster_id: &str) -> ClusterBridgeCommand {
        self.generation += 1;
        self.telemetry_generation += 1;
        self.cluster_id = Some(cluster_id.to_string());
        self.status = OverviewLoadStatus::Loading;
        self.summary = None;
        self.error_message = None;
        self.telemetry_status = OverviewLoadStatus::Idle;
        self.telemetry = None;
        self.telemetry_error = None;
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

    pub fn begin_telemetry_load(&mut self) -> Option<ClusterBridgeCommand> {
        let cluster_id = self.cluster_id.clone()?;
        self.telemetry_generation += 1;
        self.telemetry_status = OverviewLoadStatus::Loading;
        self.telemetry_error = None;
        Some(ClusterBridgeCommand::LoadOverviewTelemetry {
            cluster_id,
            generation: self.telemetry_generation,
        })
    }

    pub fn reset_for_disconnected(&mut self) {
        self.generation += 1;
        self.telemetry_generation += 1;
        self.cluster_id = None;
        self.status = OverviewLoadStatus::Idle;
        self.summary = None;
        self.error_message = None;
        self.telemetry_status = OverviewLoadStatus::Idle;
        self.telemetry = None;
        self.telemetry_error = None;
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

    pub fn apply_telemetry_loaded(
        &mut self,
        cluster_id: &str,
        generation: u64,
        telemetry: ClusterTelemetry,
    ) -> bool {
        if self.cluster_id.as_deref() == Some(cluster_id)
            && self.telemetry_generation == generation
        {
            self.telemetry_status = OverviewLoadStatus::Loaded;
            self.telemetry = Some(telemetry);
            self.telemetry_error = None;
            true
        } else {
            false
        }
    }

    pub fn apply_telemetry_failed(
        &mut self,
        cluster_id: &str,
        generation: u64,
        message: String,
    ) -> bool {
        if self.cluster_id.as_deref() == Some(cluster_id)
            && self.telemetry_generation == generation
        {
            self.telemetry_status = OverviewLoadStatus::Error;
            self.telemetry_error = Some(message);
            true
        } else {
            false
        }
    }

    pub fn set_telemetry_metric(&mut self, metric: TopConsumerMetric) {
        self.telemetry_metric = metric;
    }

    pub fn set_telemetry_scope(&mut self, scope: TopConsumerScope) {
        self.telemetry_scope = scope;
    }
}
