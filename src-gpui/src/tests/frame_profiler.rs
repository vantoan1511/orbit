use std::time::{Duration, Instant};

use super::{
    BADGE_PUBLISH_INTERVAL, FRAME_BUDGET_MS, FRAME_PROFILE_ENV_VAR, FRAME_RING_CAPACITY,
    FrameTimeProfiler,
};

#[test]
fn test_frame_profiler_disabled_is_noop() {
    let mut profiler = FrameTimeProfiler::new(false);
    assert!(!profiler.is_enabled());
    assert_eq!(FRAME_PROFILE_ENV_VAR, "ORBIT_FRAME_PROFILE");
    assert!((FRAME_BUDGET_MS - 16.667).abs() < 1e-6);

    profiler.record_frame(Duration::from_millis(8));
    profiler.record_frame_ms(12.5);

    assert_eq!(profiler.sample_count(), 0);
    assert_eq!(profiler.root_render_count(), 0);
    assert!(profiler.snapshot().is_none());
    assert!(profiler.take_publishable_snapshot(Instant::now()).is_none());
}

#[test]
fn test_frame_profiler_p50_p95_max_and_fps_math() {
    let mut profiler = FrameTimeProfiler::new(true);
    assert!(profiler.is_enabled());

    for _ in 0..95 {
        profiler.record_frame_ms(4.0);
    }
    for _ in 0..5 {
        profiler.record_frame_ms(20.0);
    }

    let snap = profiler
        .snapshot()
        .expect("enabled profiler with samples should return snapshot");
    assert_eq!(snap.sample_count, 100);
    assert_eq!(snap.root_render_count, 100);
    assert!((snap.p50_ms - 4.0).abs() < 1e-6);
    assert!((snap.p95_ms - 4.0).abs() < 1e-6);
    assert!((snap.max_ms - 20.0).abs() < 1e-6);
    // Mean = (95 * 4.0 + 5 * 20.0) / 100 = 4.8ms => 1000 / 4.8 = 208.333...
    assert!((snap.effective_fps - (1000.0 / 4.8)).abs() < 1e-3);

    // Eviction at capacity 120: push 120 more frames at 6.0ms so all old frames are evicted.
    for _ in 0..FRAME_RING_CAPACITY {
        profiler.record_frame_ms(6.0);
    }
    let evicted = profiler
        .snapshot()
        .expect("profiler should still have snapshot after eviction");
    assert_eq!(evicted.sample_count, FRAME_RING_CAPACITY);
    assert_eq!(evicted.root_render_count, 100 + FRAME_RING_CAPACITY as u64);
    assert!((evicted.p50_ms - 6.0).abs() < 1e-6);
    assert!((evicted.p95_ms - 6.0).abs() < 1e-6);
    assert!((evicted.max_ms - 6.0).abs() < 1e-6);
}

#[test]
fn test_frame_profiler_throttles_badge_publish_interval() {
    let mut profiler = FrameTimeProfiler::new(true);
    profiler.record_frame_ms(5.0);

    let t0 = Instant::now();
    let first = profiler.take_publishable_snapshot(t0);
    assert!(first.is_some(), "first publish should succeed immediately");

    let too_soon = t0 + Duration::from_millis(250);
    assert!(
        profiler.take_publishable_snapshot(too_soon).is_none(),
        "publish before 500ms interval must be throttled"
    );

    let after_interval = t0 + BADGE_PUBLISH_INTERVAL;
    let second = profiler.take_publishable_snapshot(after_interval);
    assert!(
        second.is_some(),
        "publish at or after 500ms interval should succeed"
    );
}
