use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use tokio::sync::watch;

use crate::kubernetes::watch_error::WatcherFailureClass;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatcherConnectionState {
    Connected,
    Degraded,
    Suspended,
}

pub const WATCHER_GIVE_UP_AFTER: Duration = Duration::from_secs(300);

struct WatcherHealthInner {
    healthy: HashSet<String>,
    failing: HashSet<String>,
    rejected: HashSet<String>,
    total_failures: usize,
    degraded_since: Option<Instant>,
    state: WatcherConnectionState,
}

impl WatcherHealthInner {
    fn recompute(&mut self, now: Instant) -> Option<WatcherConnectionState> {
        if self.state == WatcherConnectionState::Suspended {
            return None;
        }

        let next_state = if !self.failing.is_empty() && self.healthy.is_empty() {
            WatcherConnectionState::Degraded
        } else {
            WatcherConnectionState::Connected
        };

        match next_state {
            WatcherConnectionState::Degraded => {
                if self.state != WatcherConnectionState::Degraded {
                    self.degraded_since = Some(now);
                }
            }
            WatcherConnectionState::Connected | WatcherConnectionState::Suspended => {
                self.degraded_since = None;
            }
        }

        if next_state != self.state {
            self.state = next_state;
            Some(next_state)
        } else {
            None
        }
    }
}

pub struct WatcherHealthTracker {
    inner: Mutex<WatcherHealthInner>,
    give_up_after: Duration,
    cancel_tx: watch::Sender<bool>,
}

impl WatcherHealthTracker {
    pub fn new(give_up_after: Duration, cancel_tx: watch::Sender<bool>) -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(WatcherHealthInner {
                healthy: HashSet::new(),
                failing: HashSet::new(),
                rejected: HashSet::new(),
                total_failures: 0,
                degraded_since: None,
                state: WatcherConnectionState::Connected,
            }),
            give_up_after,
            cancel_tx,
        })
    }

    pub fn record_failure(
        &self,
        watcher_id: &str,
        class: WatcherFailureClass,
        now: Instant,
    ) -> Option<WatcherConnectionState> {
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        inner.total_failures += 1;
        if inner.state == WatcherConnectionState::Suspended {
            return None;
        }

        inner.healthy.remove(watcher_id);
        match class {
            WatcherFailureClass::Rejected => {
                inner.failing.remove(watcher_id);
                inner.rejected.insert(watcher_id.to_string());
            }
            WatcherFailureClass::Unreachable => {
                inner.rejected.remove(watcher_id);
                inner.failing.insert(watcher_id.to_string());
            }
        }

        inner.recompute(now)
    }

    pub fn record_success(&self, watcher_id: &str, now: Instant) -> Option<WatcherConnectionState> {
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if inner.state == WatcherConnectionState::Suspended {
            return None;
        }

        if inner.healthy.contains(watcher_id)
            && !inner.failing.contains(watcher_id)
            && !inner.rejected.contains(watcher_id)
        {
            return None;
        }

        inner.failing.remove(watcher_id);
        inner.rejected.remove(watcher_id);
        inner.healthy.insert(watcher_id.to_string());

        inner.recompute(now)
    }

    pub fn check_give_up(&self, now: Instant) -> Option<WatcherConnectionState> {
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        match inner.state {
            WatcherConnectionState::Degraded => {
                if let Some(degraded_since) = inner.degraded_since
                    && now.saturating_duration_since(degraded_since) >= self.give_up_after
                {
                    inner.state = WatcherConnectionState::Suspended;
                    if let Err(e) = self.cancel_tx.send(true) {
                        tracing::warn!(error = %e, "Failed to send cancel signal on watcher give-up");
                    }
                    return Some(WatcherConnectionState::Suspended);
                }
                None
            }
            WatcherConnectionState::Connected | WatcherConnectionState::Suspended => None,
        }
    }

    pub fn unregister(&self, watcher_id: &str, now: Instant) -> Option<WatcherConnectionState> {
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let removed = inner.healthy.remove(watcher_id)
            | inner.failing.remove(watcher_id)
            | inner.rejected.remove(watcher_id);
        if !removed {
            return None;
        }
        inner.recompute(now)
    }

    pub fn healthy_count(&self) -> usize {
        let inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        inner.healthy.len()
    }

    pub fn failing_count(&self) -> usize {
        let inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        inner.failing.len()
    }

    pub fn rejected_count(&self) -> usize {
        let inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        inner.rejected.len()
    }

    pub fn total_failure_records(&self) -> usize {
        let inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        inner.total_failures
    }

    pub fn state(&self) -> WatcherConnectionState {
        let inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        inner.state
    }
}

#[cfg(test)]
#[path = "tests/watch_health.rs"]
mod tests;
