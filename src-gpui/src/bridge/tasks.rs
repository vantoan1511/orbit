use super::*;

#[derive(Default)]
pub struct BridgeTaskTracker {
    handles: Vec<tokio::task::AbortHandle>,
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

    pub fn cancel_all(&mut self) {
        for handle in self.handles.drain(..) {
            handle.abort();
        }
        self.log_streams.stop_all();
        self.resource_watchers.stop_all();
    }
}
