use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use super::*;

static TEST_ID_COUNTER: AtomicU64 = AtomicU64::new(0);

fn unique_test_instance_id(label: &str) -> String {
    let seq = TEST_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    format!("vantoan1511.orbit.test.{label}.{pid}.{seq}")
}

#[test]
fn test_should_enforce_single_instance_policy_dev_vs_prod() {
    assert!(!should_enforce_single_instance_for(true));
    assert!(should_enforce_single_instance_for(false));
}

#[test]
fn test_should_signal_existing_instance_policy() {
    assert!(should_signal_existing_instance(false));
    assert!(!should_signal_existing_instance(true));
}

#[tokio::test]
async fn test_primary_then_secondary_signals_activation() {
    let instance_id = unique_test_instance_id("primary-secondary");

    let primary = acquire_with_id(&instance_id, true).expect("primary acquire must succeed");
    let (_guard, mut activation_rx) = match primary {
        SingleInstanceOutcome::Primary {
            guard,
            activation_rx,
        } => (guard, activation_rx),
        other => panic!("expected Primary outcome, got {other:?}"),
    };

    let secondary = acquire_with_id(&instance_id, true).expect("secondary acquire must succeed");
    assert!(
        matches!(secondary, SingleInstanceOutcome::Secondary { signaled: true }),
        "expected Secondary {{ signaled: true }}, got {secondary:?}"
    );

    let received = tokio::time::timeout(Duration::from_secs(2), activation_rx.recv())
        .await
        .expect("timed out waiting for activation signal");
    assert_eq!(received, Some(()));
}

#[tokio::test]
async fn test_secondary_hidden_launch_does_not_signal_activation() {
    let instance_id = unique_test_instance_id("secondary-hidden");

    let primary = acquire_with_id(&instance_id, true).expect("primary acquire must succeed");
    let (_guard, mut activation_rx) = match primary {
        SingleInstanceOutcome::Primary {
            guard,
            activation_rx,
        } => (guard, activation_rx),
        other => panic!("expected Primary outcome, got {other:?}"),
    };

    let secondary = acquire_with_id(&instance_id, false).expect("secondary acquire must succeed");
    assert!(
        matches!(secondary, SingleInstanceOutcome::Secondary { signaled: false }),
        "expected Secondary {{ signaled: false }}, got {secondary:?}"
    );

    let unexpected = tokio::time::timeout(Duration::from_millis(100), activation_rx.recv()).await;
    assert!(
        unexpected.is_err(),
        "hidden secondary launch must not trigger activation signal"
    );
}

#[test]
fn test_drop_releases_lock_for_relaunch_handoff() {
    let instance_id = unique_test_instance_id("relaunch-handoff");

    let first = acquire_with_id(&instance_id, true).expect("first acquire must succeed");
    let guard = match first {
        SingleInstanceOutcome::Primary { guard, .. } => guard,
        other => panic!("expected Primary outcome, got {other:?}"),
    };

    install_active_guard(guard);
    release_active_guard();

    let second = acquire_with_id(&instance_id, true).expect("second acquire must succeed");
    assert!(
        matches!(second, SingleInstanceOutcome::Primary { .. }),
        "expected Primary after releasing active guard, got {second:?}"
    );
}

#[tokio::test]
async fn test_multiple_secondary_launches_each_deliver_activation() {
    let instance_id = unique_test_instance_id("multi-secondary");

    let primary = acquire_with_id(&instance_id, true).expect("primary acquire must succeed");
    let (_guard, mut activation_rx) = match primary {
        SingleInstanceOutcome::Primary {
            guard,
            activation_rx,
        } => (guard, activation_rx),
        other => panic!("expected Primary outcome, got {other:?}"),
    };

    for attempt in 1..=2 {
        let secondary =
            acquire_with_id(&instance_id, true).expect("secondary acquire must succeed");
        assert!(
            matches!(secondary, SingleInstanceOutcome::Secondary { signaled: true }),
            "attempt {attempt}: expected Secondary {{ signaled: true }}, got {secondary:?}"
        );
        let received = tokio::time::timeout(Duration::from_secs(2), activation_rx.recv())
            .await
            .expect("timed out waiting for activation signal");
        assert_eq!(received, Some(()), "attempt {attempt} must deliver activation");
    }
}

#[test]
fn test_updater_relaunch_releases_single_instance_guard_first() {
    let app_update_src = include_str!("../bridge/commands/app_update.rs");
    let release_pos = app_update_src
        .find("crate::single_instance::release_active_guard();")
        .expect("apply_and_relaunch must release the active single-instance guard");
    let relaunch_pos = app_update_src
        .find("relaunch(&target_exe)")
        .expect("apply_and_relaunch must call relaunch(&target_exe)");
    assert!(
        release_pos < relaunch_pos,
        "release_active_guard() must run before relaunch(&target_exe)"
    );
}

#[cfg(not(target_os = "windows"))]
#[test]
fn test_unix_recovers_from_stale_socket_file() {
    use std::os::unix::net::UnixListener;

    let instance_id = unique_test_instance_id("unix-stale");
    let socket_path = unix_socket_path(&instance_id);
    let _ = std::fs::remove_file(&socket_path);
    {
        let _listener = UnixListener::bind(&socket_path).expect("bind stale socket");
    }
    assert!(socket_path.exists(), "stale socket file must remain on disk");

    let outcome = acquire_with_id(&instance_id, true).expect("acquire must recover stale socket");
    assert!(
        matches!(outcome, SingleInstanceOutcome::Primary { .. }),
        "expected Primary after stale socket cleanup, got {outcome:?}"
    );
}
