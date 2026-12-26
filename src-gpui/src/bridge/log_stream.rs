use std::collections::HashMap;

use orbit_core::kubernetes::logs::LogStreamMessage;
use tokio::sync::mpsc;

use super::*;
use crate::state::{ClusterBridgeEvent, LogLineChunk};

pub(super) fn push_log_chunk(
    pending: &mut Vec<LogLineChunk>,
    pending_lines: &mut usize,
    pod: String,
    container: String,
    lines: Vec<String>,
) {
    if lines.is_empty() {
        return;
    }
    *pending_lines += lines.len();
    if let Some(last) = pending.last_mut()
        && last.pod == pod
        && last.container == container
    {
        last.lines.extend(lines);
        return;
    }
    pending.push(LogLineChunk {
        pod,
        container,
        lines,
    });
}

pub(super) fn flush_pending_log_chunks(
    pending: &mut Vec<LogLineChunk>,
    pending_lines: &mut usize,
    event_tx: &mpsc::UnboundedSender<ClusterBridgeEvent>,
    cluster_id: &str,
    stream_id: u64,
) {
    if pending.is_empty() {
        return;
    }
    let chunks = std::mem::take(pending);
    *pending_lines = 0;
    let _ = event_tx.send(ClusterBridgeEvent::LogLinesBatch {
        cluster_id: cluster_id.to_string(),
        stream_id,
        chunks,
    });
}

pub async fn forward_log_stream_messages(
    cluster_id: String,
    stream_id: u64,
    mut msg_rx: mpsc::UnboundedReceiver<LogStreamMessage>,
    event_tx: mpsc::UnboundedSender<ClusterBridgeEvent>,
) {
    let mut pending: Vec<LogLineChunk> = Vec::new();
    let mut pending_lines: usize = 0;
    let mut flush_tick = tokio::time::interval(LOG_BRIDGE_FLUSH_INTERVAL);
    flush_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            biased;
            maybe_msg = msg_rx.recv() => {
                let Some(msg) = maybe_msg else {
                    break;
                };
                match msg {
                    LogStreamMessage::Lines { pod, container, lines } => {
                        push_log_chunk(&mut pending, &mut pending_lines, pod, container, lines);
                        if pending_lines >= LOG_BRIDGE_MAX_BATCH_LINES {
                            flush_pending_log_chunks(
                                &mut pending,
                                &mut pending_lines,
                                &event_tx,
                                &cluster_id,
                                stream_id,
                            );
                        }
                    }
                    LogStreamMessage::SystemNotice { pod, container, message } => {
                        push_log_chunk(&mut pending, &mut pending_lines, pod, container, vec![message]);
                        if pending_lines >= LOG_BRIDGE_MAX_BATCH_LINES {
                            flush_pending_log_chunks(
                                &mut pending,
                                &mut pending_lines,
                                &event_tx,
                                &cluster_id,
                                stream_id,
                            );
                        }
                    }
                    LogStreamMessage::Error { message, .. } => {
                        flush_pending_log_chunks(
                            &mut pending,
                            &mut pending_lines,
                            &event_tx,
                            &cluster_id,
                            stream_id,
                        );
                        let _ = event_tx.send(ClusterBridgeEvent::LogStreamStatus {
                            cluster_id: cluster_id.clone(),
                            stream_id,
                            message,
                            is_error: true,
                        });
                    }
                    LogStreamMessage::Reconnecting {
                        attempt,
                        delay_secs,
                        reason,
                        ..
                    } => {
                        flush_pending_log_chunks(
                            &mut pending,
                            &mut pending_lines,
                            &event_tx,
                            &cluster_id,
                            stream_id,
                        );
                        let message = format!(
                            "{reason} — reconnecting in {delay_secs}s (attempt {attempt})..."
                        );
                        let _ = event_tx.send(ClusterBridgeEvent::LogStreamStatus {
                            cluster_id: cluster_id.clone(),
                            stream_id,
                            message,
                            is_error: false,
                        });
                    }
                    LogStreamMessage::Connected { .. } => {
                        let _ = event_tx.send(ClusterBridgeEvent::LogStreamConnected {
                            cluster_id: cluster_id.clone(),
                            stream_id,
                        });
                    }
                    LogStreamMessage::PreviousUnavailable { message, .. } => {
                        flush_pending_log_chunks(
                            &mut pending,
                            &mut pending_lines,
                            &event_tx,
                            &cluster_id,
                            stream_id,
                        );
                        let _ = event_tx.send(ClusterBridgeEvent::LogStreamStatus {
                            cluster_id: cluster_id.clone(),
                            stream_id,
                            message,
                            is_error: false,
                        });
                    }
                    LogStreamMessage::Ended { .. } => {}
                }
            }
            _ = flush_tick.tick(), if !pending.is_empty() => {
                flush_pending_log_chunks(
                    &mut pending,
                    &mut pending_lines,
                    &event_tx,
                    &cluster_id,
                    stream_id,
                );
            }
        }
    }

    flush_pending_log_chunks(
        &mut pending,
        &mut pending_lines,
        &event_tx,
        &cluster_id,
        stream_id,
    );
    let _ = event_tx.send(ClusterBridgeEvent::LogStreamEnded {
        cluster_id,
        stream_id,
    });
}

#[derive(Default)]
pub struct ActiveLogStream {
    cluster_id: String,
    cancel_txs: Vec<tokio::sync::oneshot::Sender<()>>,
    abort_handles: Vec<tokio::task::AbortHandle>,
}

#[derive(Default)]
pub struct LogStreamRegistry {
    streams: HashMap<u64, ActiveLogStream>,
}

impl LogStreamRegistry {
    pub fn register(
        &mut self,
        cluster_id: impl Into<String>,
        stream_id: u64,
        cancel_txs: Vec<tokio::sync::oneshot::Sender<()>>,
        abort_handles: Vec<tokio::task::AbortHandle>,
    ) {
        self.stop(stream_id);
        self.streams.insert(
            stream_id,
            ActiveLogStream {
                cluster_id: cluster_id.into(),
                cancel_txs,
                abort_handles,
            },
        );
    }

    pub fn stop(&mut self, stream_id: u64) {
        if let Some(active) = self.streams.remove(&stream_id) {
            for tx in active.cancel_txs {
                let _ = tx.send(());
            }
            for handle in active.abort_handles {
                handle.abort();
            }
        }
    }

    pub fn stop_for_cluster(&mut self, cluster_id: &str) {
        let keys: Vec<u64> = self
            .streams
            .iter()
            .filter(|(_, s)| s.cluster_id == cluster_id)
            .map(|(id, _)| *id)
            .collect();
        for stream_id in keys {
            self.stop(stream_id);
        }
    }

    pub fn stop_all(&mut self) {
        let keys: Vec<u64> = self.streams.keys().copied().collect();
        for stream_id in keys {
            self.stop(stream_id);
        }
    }

    #[cfg(test)]
    pub fn active_count(&self) -> usize {
        self.streams.len()
    }

    #[cfg(test)]
    pub fn active_count_for_cluster(&self, cluster_id: &str) -> usize {
        self.streams
            .values()
            .filter(|s| s.cluster_id == cluster_id)
            .count()
    }
}
