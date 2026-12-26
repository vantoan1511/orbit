use std::collections::HashMap;
use tokio::sync::watch;

use super::*;

#[derive(Default)]
pub struct BridgeTaskTracker {
    handles: Vec<tokio::task::AbortHandle>,
    active_drains: HashMap<u64, watch::Sender<bool>>,
    pub log_streams: LogStreamRegistry,
    pub resource_watchers: ResourceWatcherRegistry,
    pub terminals: orbit_core::terminal::TerminalSessionManager,
}

impl BridgeTaskTracker {
    pub fn spawn<F>(&mut self, future: F)
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        self.handles.retain(|h| !h.is_finished());
        let handle = tokio::spawn(future).abort_handle();
        self.handles.push(handle);
    }

    pub fn register_drain(&mut self, drain_id: u64) -> watch::Receiver<bool> {
        self.active_drains.retain(|_, tx| !tx.is_closed());
        let (tx, rx) = watch::channel(false);
        self.active_drains.insert(drain_id, tx);
        rx
    }

    pub fn cancel_drain(&mut self, drain_id: u64) -> bool {
        if let Some(tx) = self.active_drains.get(&drain_id) {
            let _ = tx.send(true);
            true
        } else {
            false
        }
    }

    pub fn cancel_all(&mut self) {
        for (_, tx) in self.active_drains.drain() {
            let _ = tx.send(true);
        }
        for handle in self.handles.drain(..) {
            handle.abort();
        }
        self.log_streams.stop_all();
        self.resource_watchers.stop_all();
    }

    #[cfg(test)]
    pub fn tracked_task_count(&self) -> usize {
        self.handles.len()
    }
}
