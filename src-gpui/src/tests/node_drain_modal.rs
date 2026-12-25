use super::*;
use orbit_core::kubernetes::nodes::DrainPodProgress;

#[test]
fn test_node_drain_modal_defaults_and_option_validation() {
    let mut modal = NodeDrainModalState::new("prod-ctx", "prod", "worker-1", "Ready", 12);
    assert!(modal.options.ignore_daemonsets);
    assert!(!modal.options.delete_empty_dir_data);
    assert!(!modal.options.force);
    assert_eq!(modal.parsed_grace_period(), Ok(None));
    assert_eq!(modal.parsed_timeout(), Ok(DEFAULT_DRAIN_TIMEOUT_SECS));
    assert!(modal.can_submit());
    assert!(modal.can_dismiss());

    modal.grace_period_input = "-5".to_string();
    assert!(modal.parsed_grace_period().is_err());
    assert!(!modal.can_submit());

    modal.grace_period_input = "45".to_string();
    assert_eq!(modal.parsed_grace_period(), Ok(Some(45)));
    assert!(modal.can_submit());

    modal.timeout_input = "5".to_string();
    assert!(modal.parsed_timeout().is_err());
    assert!(!modal.can_submit());

    modal.timeout_input = "4000".to_string();
    assert!(modal.parsed_timeout().is_err());
    assert!(!modal.can_submit());
}

#[test]
fn test_node_drain_modal_step_increment_decrement() {
    let mut modal = NodeDrainModalState::new("prod-ctx", "prod", "worker-1", "Ready", 5);
    modal.step_grace_period(DEFAULT_GRACE_STEP_SECS);
    assert_eq!(modal.grace_period_input, "35");
    modal.step_grace_period(-100);
    assert_eq!(modal.grace_period_input, "0");

    modal.step_timeout(DEFAULT_TIMEOUT_STEP_SECS);
    assert_eq!(modal.timeout_input, "330");
    modal.step_timeout(-1000);
    assert_eq!(modal.timeout_input, MIN_DRAIN_TIMEOUT_SECS.to_string());
}

#[test]
fn test_node_drain_modal_lifecycle_transitions_and_progress_pct() {
    let mut modal = NodeDrainModalState::new("prod-ctx", "prod", "worker-1", "Ready", 3);
    let opts = modal.build_options().expect("valid options");
    modal.begin_drain(99, opts);
    assert!(modal.is_running());
    assert!(!modal.can_dismiss());
    assert_eq!(modal.progress_pct(), 0.0);

    modal.apply_progress(DrainProgressUpdate {
        phase: DrainPhase::Evicting,
        cordoned: true,
        total_evictable: 2,
        evicted_count: 1,
        skipped_count: 1,
        failed_count: 0,
        retrying_count: 0,
        pods: vec![
            DrainPodProgress {
                namespace: "default".to_string(),
                name: "p1".to_string(),
                status: PodEvictionStatus::Evicted,
            },
            DrainPodProgress {
                namespace: "default".to_string(),
                name: "p2".to_string(),
                status: PodEvictionStatus::Evicting,
            },
        ],
        message: None,
    });
    assert_eq!(modal.progress_pct(), 50.0);

    modal.finish(DrainReport {
        node_name: "worker-1".to_string(),
        cordoned: true,
        cancelled: false,
        evicted: 2,
        skipped: 1,
        failed: 0,
        pods: Vec::new(),
        error: None,
    });
    assert!(modal.is_finished());
    assert!(modal.can_dismiss());
    assert_eq!(modal.progress_pct(), 100.0);
}
