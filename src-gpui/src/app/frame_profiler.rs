use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub const FRAME_PROFILE_ENV_VAR: &str = "ORBIT_FRAME_PROFILE";
pub const FRAME_BUDGET_MS: f64 = 16.667;
pub const FRAME_RING_CAPACITY: usize = 120;
pub const BADGE_PUBLISH_INTERVAL: Duration = Duration::from_millis(500);
pub const LOG_SUMMARY_INTERVAL: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameProfileSnapshot {
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub max_ms: f64,
    pub effective_fps: f64,
    pub sample_count: usize,
    pub root_render_count: u64,
}

impl FrameProfileSnapshot {
    pub fn format_badge(&self) -> String {
        format!(
            "{:.0} FPS · p50 {:.1}ms · p95 {:.1}ms",
            self.effective_fps, self.p50_ms, self.p95_ms
        )
    }

    pub fn format_summary(&self) -> String {
        format!(
            "[orbit-gpui frame] fps={:.1} p50={:.2}ms p95={:.2}ms max={:.2}ms samples={} root_renders={}",
            self.effective_fps,
            self.p50_ms,
            self.p95_ms,
            self.max_ms,
            self.sample_count,
            self.root_render_count
        )
    }
}

pub struct FrameTimeProfiler {
    enabled: bool,
    samples_ms: VecDeque<f64>,
    root_render_count: u64,
    last_badge_publish: Option<Instant>,
    last_log_publish: Option<Instant>,
}

impl FrameTimeProfiler {
    pub fn from_env() -> Self {
        let enabled =
            std::env::var_os(FRAME_PROFILE_ENV_VAR).is_some_and(|v| !v.is_empty() && v != "0");
        Self::new(enabled)
    }

    pub fn new(enabled: bool) -> Self {
        let capacity = if enabled { FRAME_RING_CAPACITY } else { 0 };
        Self {
            enabled,
            samples_ms: VecDeque::with_capacity(capacity),
            root_render_count: 0,
            last_badge_publish: None,
            last_log_publish: None,
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn record_frame(&mut self, duration: Duration) {
        self.record_frame_ms(duration.as_secs_f64() * 1000.0);
    }

    pub fn record_frame_ms(&mut self, duration_ms: f64) {
        if !self.enabled {
            return;
        }
        if self.samples_ms.len() >= FRAME_RING_CAPACITY {
            self.samples_ms.pop_front();
        }
        self.samples_ms.push_back(duration_ms.max(0.0));
        self.root_render_count = self.root_render_count.saturating_add(1);
    }

    pub fn root_render_count(&self) -> u64 {
        self.root_render_count
    }

    pub fn sample_count(&self) -> usize {
        self.samples_ms.len()
    }

    pub fn snapshot(&self) -> Option<FrameProfileSnapshot> {
        if !self.enabled || self.samples_ms.is_empty() {
            return None;
        }

        let mut sorted: Vec<f64> = self.samples_ms.iter().copied().collect();
        sorted.sort_by(f64::total_cmp);

        let n = sorted.len();
        let p50_ms = nearest_rank_percentile(&sorted, 0.50);
        let p95_ms = nearest_rank_percentile(&sorted, 0.95);
        let max_ms = sorted.last().copied().unwrap_or(0.0);
        let mean_ms = sorted.iter().sum::<f64>() / n as f64;
        let effective_fps = if mean_ms > 0.0 {
            1000.0 / mean_ms
        } else {
            0.0
        };

        Some(FrameProfileSnapshot {
            p50_ms,
            p95_ms,
            max_ms,
            effective_fps,
            sample_count: n,
            root_render_count: self.root_render_count,
        })
    }

    pub fn take_publishable_snapshot(&mut self, now: Instant) -> Option<FrameProfileSnapshot> {
        if !self.enabled {
            return None;
        }
        let due = self
            .last_badge_publish
            .is_none_or(|last| now.saturating_duration_since(last) >= BADGE_PUBLISH_INTERVAL);
        if !due {
            return None;
        }
        let snapshot = self.snapshot()?;
        self.last_badge_publish = Some(now);
        Some(snapshot)
    }

    pub fn maybe_log_summary(&mut self, now: Instant) {
        if !self.enabled {
            return;
        }
        let due = self
            .last_log_publish
            .is_none_or(|last| now.saturating_duration_since(last) >= LOG_SUMMARY_INTERVAL);
        if !due {
            return;
        }
        let Some(snapshot) = self.snapshot() else {
            return;
        };
        self.last_log_publish = Some(now);
        let summary = snapshot.format_summary();
        tracing::info!(
            fps = snapshot.effective_fps,
            p50_ms = snapshot.p50_ms,
            p95_ms = snapshot.p95_ms,
            max_ms = snapshot.max_ms,
            samples = snapshot.sample_count,
            root_renders = snapshot.root_render_count,
            summary = %summary,
            "orbit-gpui frame profile"
        );
        eprintln!("{summary}");
    }
}

fn nearest_rank_percentile(sorted: &[f64], percentile: f64) -> f64 {
    let n = sorted.len();
    if n == 0 {
        return 0.0;
    }
    let rank = ((percentile * n as f64).ceil() as usize)
        .saturating_sub(1)
        .min(n - 1);
    sorted[rank]
}

#[cfg(test)]
#[path = "../tests/frame_profiler.rs"]
mod tests;
