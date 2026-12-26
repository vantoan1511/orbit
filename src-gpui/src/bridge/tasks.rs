use std::collections::HashMap;
use tokio::sync::watch;

use super::*;

#[derive(Default)]
pub struct BridgeTaskTracker {
    handles_by_cluster: HashMap<Option<String>, Vec<tokio::task::AbortHandle>>,
    active_drains: HashMap<u64, (Option<String>, watch::Sender<bool>)>,
    pub log_streams: LogStreamRegistry,
    pub resource_watchers: ResourceWatcherRegistry,
    pub terminals: orbit_core::terminal::TerminalSessionManager,
}

impl BridgeTaskTracker {
    fn spawn_scoped<F>(&mut self, cluster_id: Option<String>, future: F)
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        let bucket = self.handles_by_cluster.entry(cluster_id).or_default();
        bucket.retain(|h| !h.is_finished());
        bucket.push(tokio::spawn(future).abort_handle());
    }

    pub fn spawn<F>(&mut self, future: F)
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        self.spawn_scoped(None, future);
    }

    pub fn spawn_for_cluster<F>(&mut self, cluster_id: impl Into<String>, future: F)
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        self.spawn_scoped(Some(cluster_id.into()), future);
    }

    pub fn register_drain_for_cluster(
        &mut self,
        cluster_id: impl Into<String>,
        drain_id: u64,
    ) -> watch::Receiver<bool> {
        self.active_drains.retain(|_, (_, tx)| !tx.is_closed());
        let (tx, rx) = watch::channel(false);
        self.active_drains
            .insert(drain_id, (Some(cluster_id.into()), tx));
        rx
    }

    pub fn cancel_drain(&mut self, drain_id: u64) -> bool {
        if let Some((_, tx)) = self.active_drains.get(&drain_id) {
            let _ = tx.send(true);
            true
        } else {
            false
        }
    }

    pub fn cancel_cluster(&mut self, cluster_id: &str) {
        let key = Some(cluster_id.to_string());
        if let Some(handles) = self.handles_by_cluster.remove(&key) {
            for handle in handles {
                handle.abort();
            }
        }
        let drain_ids: Vec<u64> = self
            .active_drains
            .iter()
            .filter(|(_, (cid, _))| cid.as_deref() == Some(cluster_id))
            .map(|(id, _)| *id)
            .collect();
        for drain_id in drain_ids {
            if let Some((_, tx)) = self.active_drains.remove(&drain_id) {
                let _ = tx.send(true);
            }
        }
        self.log_streams.stop_for_cluster(cluster_id);
        self.resource_watchers.stop_cluster(cluster_id);
    }

    pub fn cancel_all(&mut self) {
        for (_, (_, tx)) in self.active_drains.drain() {
            let _ = tx.send(true);
        }
        for (_, handles) in self.handles_by_cluster.drain() {
            for handle in handles {
                handle.abort();
            }
        }
        self.log_streams.stop_all();
        self.resource_watchers.stop_all();
    }

    #[cfg(test)]
    pub fn tracked_task_count(&self) -> usize {
        self.handles_by_cluster.values().map(Vec::len).sum()
    }

    #[cfg(test)]
    pub fn tracked_task_count_for_cluster(&self, cluster_id: &str) -> usize {
        self.handles_by_cluster
            .get(&Some(cluster_id.to_string()))
            .map_or(0, Vec::len)
    }
}
