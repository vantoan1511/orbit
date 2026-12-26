use super::*;

#[test]
fn first_failure_transitions_to_degraded_once() {
    let (tx, _rx) = watch::channel(false);
    let tracker = WatcherHealthTracker::new(WATCHER_GIVE_UP_AFTER, tx);
    let t0 = Instant::now();

    let res1 = tracker.record_failure("pods:Pod", WatcherFailureClass::Unreachable, t0);
    assert_eq!(res1, Some(WatcherConnectionState::Degraded));

    for i in 2..=5 {
        let res = tracker.record_failure(
            &format!("res{i}:Kind"),
            WatcherFailureClass::Unreachable,
            t0,
        );
        assert_eq!(res, None);
    }

    assert_eq!(tracker.failing_count(), 5);
    assert_eq!(tracker.state(), WatcherConnectionState::Degraded);
}

#[test]
fn rejected_failures_never_degrade_or_suspend() {
    let (tx, rx) = watch::channel(false);
    let give_up = Duration::from_secs(10);
    let tracker = WatcherHealthTracker::new(give_up, tx);
    let t0 = Instant::now();

    let res = tracker.record_failure("secrets", WatcherFailureClass::Rejected, t0);
    assert_eq!(res, None);
    assert_eq!(tracker.state(), WatcherConnectionState::Connected);
    assert_eq!(tracker.rejected_count(), 1);
    assert_eq!(tracker.failing_count(), 0);

    let res_give_up = tracker.check_give_up(t0 + Duration::from_secs(100));
    assert_eq!(res_give_up, None);
    assert!(!*rx.borrow());
    assert_eq!(tracker.state(), WatcherConnectionState::Connected);
}

#[test]
fn one_unreachable_among_healthy_never_suspends() {
    let (tx, rx) = watch::channel(false);
    let give_up = Duration::from_secs(10);
    let tracker = WatcherHealthTracker::new(give_up, tx);
    let t0 = Instant::now();

    tracker.record_success("pods", t0);
    let res = tracker.record_failure("jobs", WatcherFailureClass::Unreachable, t0);
    assert_eq!(res, None);
    assert_eq!(tracker.state(), WatcherConnectionState::Connected);

    let res_give_up = tracker.check_give_up(t0 + give_up);
    assert_eq!(res_give_up, None);
    assert!(!*rx.borrow());
    assert_eq!(tracker.state(), WatcherConnectionState::Connected);
}

#[test]
fn all_failing_unreachable_suspends_and_cancels() {
    let (tx, rx) = watch::channel(false);
    let give_up = Duration::from_secs(10);
    let tracker = WatcherHealthTracker::new(give_up, tx);
    let t0 = Instant::now();

    tracker.record_failure("watcher-a", WatcherFailureClass::Unreachable, t0);

    let res_before = tracker.check_give_up(t0 + Duration::from_secs(9));
    assert_eq!(res_before, None);
    assert!(!*rx.borrow());

    let res_at = tracker.check_give_up(t0 + Duration::from_secs(10));
    assert_eq!(res_at, Some(WatcherConnectionState::Suspended));
    assert!(*rx.borrow());
    assert_eq!(tracker.state(), WatcherConnectionState::Suspended);
}

#[test]
fn success_recovers_from_degraded_and_resets_clock() {
    let (tx, rx) = watch::channel(false);
    let give_up = Duration::from_secs(10);
    let tracker = WatcherHealthTracker::new(give_up, tx);
    let t0 = Instant::now();

    assert_eq!(
        tracker.record_failure("watcher-a", WatcherFailureClass::Unreachable, t0),
        Some(WatcherConnectionState::Degraded)
    );
    assert_eq!(
        tracker.record_success("watcher-a", t0),
        Some(WatcherConnectionState::Connected)
    );
    assert_eq!(tracker.state(), WatcherConnectionState::Connected);

    let t1 = t0 + Duration::from_secs(50);
    tracker.record_failure("watcher-a", WatcherFailureClass::Unreachable, t1);
    assert_eq!(tracker.check_give_up(t1 + Duration::from_secs(8)), None);
    assert!(!*rx.borrow());

    assert_eq!(
        tracker.check_give_up(t1 + Duration::from_secs(10)),
        Some(WatcherConnectionState::Suspended)
    );
    assert!(*rx.borrow());
}

#[test]
fn suspended_state_is_sticky() {
    let (tx, _rx) = watch::channel(false);
    let give_up = Duration::from_secs(10);
    let tracker = WatcherHealthTracker::new(give_up, tx);
    let t0 = Instant::now();

    tracker.record_failure("watcher-a", WatcherFailureClass::Unreachable, t0);
    tracker.check_give_up(t0 + Duration::from_secs(10));
    assert_eq!(tracker.state(), WatcherConnectionState::Suspended);

    assert_eq!(tracker.record_success("watcher-a", t0), None);
    assert_eq!(tracker.state(), WatcherConnectionState::Suspended);
    assert_eq!(tracker.check_give_up(t0 + Duration::from_secs(20)), None);
}

#[test]
fn unregister_failing_watcher_recovers_to_connected_and_clears_give_up_clock() {
    let (tx, rx) = watch::channel(false);
    let give_up = Duration::from_secs(10);
    let tracker = WatcherHealthTracker::new(give_up, tx);
    let t0 = Instant::now();

    assert_eq!(
        tracker.record_failure("jobs:Job", WatcherFailureClass::Unreachable, t0),
        Some(WatcherConnectionState::Degraded)
    );
    assert_eq!(tracker.failing_count(), 1);

    let t1 = t0 + Duration::from_secs(5);
    assert_eq!(
        tracker.unregister("jobs:Job", t1),
        Some(WatcherConnectionState::Connected)
    );
    assert_eq!(tracker.failing_count(), 0);
    assert_eq!(tracker.state(), WatcherConnectionState::Connected);
    assert_eq!(tracker.check_give_up(t1 + give_up), None);
    assert!(!*rx.borrow());
}

#[test]
fn unregister_last_healthy_watcher_while_others_failing_transitions_to_degraded() {
    let (tx, rx) = watch::channel(false);
    let give_up = Duration::from_secs(10);
    let tracker = WatcherHealthTracker::new(give_up, tx);
    let t0 = Instant::now();

    tracker.record_success("pods:Pod", t0);
    assert_eq!(
        tracker.record_failure("jobs:Job", WatcherFailureClass::Unreachable, t0),
        None
    );
    assert_eq!(tracker.healthy_count(), 1);
    assert_eq!(tracker.state(), WatcherConnectionState::Connected);

    let t1 = t0 + Duration::from_secs(3);
    assert_eq!(
        tracker.unregister("pods:Pod", t1),
        Some(WatcherConnectionState::Degraded)
    );
    assert_eq!(tracker.healthy_count(), 0);
    assert_eq!(tracker.state(), WatcherConnectionState::Degraded);
    assert_eq!(
        tracker.check_give_up(t1 + give_up),
        Some(WatcherConnectionState::Suspended)
    );
    assert!(*rx.borrow());
}

#[test]
fn unregister_rejected_and_unknown_ids_are_clean_and_idempotent() {
    let (tx, _rx) = watch::channel(false);
    let tracker = WatcherHealthTracker::new(WATCHER_GIVE_UP_AFTER, tx);
    let t0 = Instant::now();

    tracker.record_failure("secrets:Secret", WatcherFailureClass::Rejected, t0);
    assert_eq!(tracker.rejected_count(), 1);

    assert_eq!(tracker.unregister("secrets:Secret", t0), None);
    assert_eq!(tracker.rejected_count(), 0);

    assert_eq!(tracker.unregister("secrets:Secret", t0), None);
    assert_eq!(tracker.unregister("does:NotExist", t0), None);
}

#[test]
fn unregister_after_suspended_clears_sets_without_leaving_suspended() {
    let (tx, _rx) = watch::channel(false);
    let give_up = Duration::from_secs(10);
    let tracker = WatcherHealthTracker::new(give_up, tx);
    let t0 = Instant::now();

    tracker.record_failure("watcher-a", WatcherFailureClass::Unreachable, t0);
    assert_eq!(
        tracker.check_give_up(t0 + give_up),
        Some(WatcherConnectionState::Suspended)
    );

    assert_eq!(tracker.unregister("watcher-a", t0 + give_up), None);
    assert_eq!(tracker.failing_count(), 0);
    assert_eq!(tracker.state(), WatcherConnectionState::Suspended);
}
