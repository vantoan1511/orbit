use std::sync::Arc;

use orbit_core::kubernetes::manager::KubeManager;
use tokio::sync::{RwLock, mpsc};

use crate::state::{
    ClusterBridgeCommand, ClusterBridgeEvent,
};
use super::*;

mod cluster;
mod loaders_workloads;
mod loaders_resources;
mod editing;
mod actions;
mod streams;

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
    let Some(cmd) = cluster::handle(cmd, manager, event_tx, tracker).await else {
        return;
    };
    let Some(cmd) = loaders_workloads::handle(cmd, manager, event_tx, tracker).await else {
        return;
    };
    let Some(cmd) = loaders_resources::handle(cmd, manager, event_tx, tracker).await else {
        return;
    };
    let Some(cmd) = editing::handle(cmd, manager, event_tx, tracker).await else {
        return;
    };
    let Some(cmd) = actions::handle(cmd, manager, event_tx, tracker).await else {
        return;
    };
    let _ = streams::handle(cmd, manager, event_tx, tracker).await;
}
