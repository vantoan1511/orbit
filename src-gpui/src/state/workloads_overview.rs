
use orbit_core::kubernetes::workloads_overview::WorkloadsOverviewSnapshot;

use super::*;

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
