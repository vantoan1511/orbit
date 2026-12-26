use super::*;
use std::time::Duration;
use tokio::sync::mpsc;

#[test]
fn test_resolve_shell_prefers_explicit_then_config_then_default() {
    assert!(is_allowed_shell("pwsh"));
    assert!(is_allowed_shell("pwsh.exe"));
    assert!(is_allowed_shell("powershell.exe"));
    assert!(is_allowed_shell("cmd.exe"));
    assert!(is_allowed_shell("/bin/bash"));
    assert!(is_allowed_shell("/usr/bin/zsh"));
    assert!(!is_allowed_shell("python.exe"));
    assert!(!is_allowed_shell("/usr/bin/rm"));

    // Explicit allowed shell takes priority over config shell
    let resolved = resolve_shell(Some("cmd.exe".to_string()), Some("bash".to_string()));
    assert!(
        resolved.to_ascii_lowercase().contains("cmd"),
        "expected cmd shell, got: {resolved}"
    );

    // Disallowed or empty explicit shell falls back to config shell
    let resolved = resolve_shell(Some("".to_string()), Some("bash".to_string()));
    assert!(
        resolved.to_ascii_lowercase().contains("bash"),
        "expected bash from config fallback, got: {resolved}"
    );

    let resolved = resolve_shell(
        Some("not-a-shell.exe".to_string()),
        Some("sh".to_string()),
    );
    assert!(
        resolved.to_ascii_lowercase().contains("sh"),
        "expected sh from config fallback, got: {resolved}"
    );

    // Both disallowed/none falls back to platform default
    let resolved = resolve_shell(None, Some("   ".to_string()));
    assert!(!resolved.trim().is_empty());
    assert!(is_allowed_shell(&resolved));
}

#[test]
fn test_terminal_dimensions_clamps_zero_to_minimum() {
    assert_eq!(
        TerminalDimensions { cols: 0, rows: 0 }.sanitized(),
        TerminalDimensions { cols: 1, rows: 1 }
    );
    assert_eq!(
        TerminalDimensions { cols: 120, rows: 0 }.sanitized(),
        TerminalDimensions { cols: 120, rows: 1 }
    );
    assert_eq!(
        TerminalDimensions { cols: 80, rows: 24 }.sanitized(),
        TerminalDimensions { cols: 80, rows: 24 }
    );
}

#[tokio::test]
async fn test_local_pty_session_lifecycle_write_read_resize_close() {
    let mut manager = TerminalSessionManager::new();
    let (tx, mut rx) = mpsc::unbounded_channel();

    manager.open_local(
        OpenLocalTerminalParams {
            session_id: "local-1".to_string(),
            shell: None,
            size: TerminalDimensions { cols: 80, rows: 24 },
        },
        None,
        tx,
    );

    // Expect Started event first
    let first = tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .expect("timed out waiting for Started event")
        .expect("channel closed unexpectedly");
    match first {
        TerminalStreamEvent::Started { session_id, shell } => {
            assert_eq!(session_id, "local-1");
            assert!(!shell.is_empty());
        }
        other => panic!("expected Started event, got: {other:?}"),
    }

    assert!(manager.has_session("local-1"));

    // Resize (both new size and duplicate size should not panic)
    manager.resize("local-1", TerminalDimensions { cols: 100, rows: 30 });
    manager.resize("local-1", TerminalDimensions { cols: 100, rows: 30 });

    // Send a simple echo command and verify we receive output bytes
    manager.send_input("local-1", b"echo orbit_pty_ok\r\n".to_vec());

    let mut received_output = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while tokio::time::Instant::now() < deadline {
        match tokio::time::timeout(Duration::from_millis(500), rx.recv()).await {
            Ok(Some(TerminalStreamEvent::Output { session_id, data })) => {
                assert_eq!(session_id, "local-1");
                if !data.is_empty() {
                    received_output = true;
                    break;
                }
            }
            Ok(Some(_)) => {}
            _ => break,
        }
    }
    assert!(received_output, "expected at least one Output chunk from local PTY");

    // Close cleanly without hanging
    manager.close_session("local-1");
    assert!(!manager.has_session("local-1"));
}

#[test]
fn test_close_all_pod_sessions_leaves_local_sessions_intact() {
    let mut manager = TerminalSessionManager::new();
    let (tx, _rx) = mpsc::unbounded_channel();

    manager.open_local(
        OpenLocalTerminalParams {
            session_id: "local-keep".to_string(),
            shell: None,
            size: TerminalDimensions::default(),
        },
        None,
        tx,
    );
    manager.insert_mock_pod_session("pod-1".to_string(), "ctx-a");
    manager.insert_mock_pod_session("pod-2".to_string(), "ctx-b");

    let mut closed = manager.close_all_pod_sessions();
    closed.sort();

    assert_eq!(closed, vec!["pod-1".to_string(), "pod-2".to_string()]);
    assert!(manager.has_session("local-keep"));
    assert!(!manager.has_session("pod-1"));
    assert!(!manager.has_session("pod-2"));

    manager.close_all();
    assert!(!manager.has_session("local-keep"));
}

#[test]
fn test_close_pod_sessions_for_cluster_isolates_clusters_and_preserves_local() {
    let mut manager = TerminalSessionManager::new();
    let (tx, _rx) = mpsc::unbounded_channel();

    manager.open_local(
        OpenLocalTerminalParams {
            session_id: "local-keep".to_string(),
            shell: None,
            size: TerminalDimensions::default(),
        },
        None,
        tx,
    );
    manager.insert_mock_pod_session("pod-a1".to_string(), "ctx-a");
    manager.insert_mock_pod_session("pod-a2".to_string(), "ctx-a");
    manager.insert_mock_pod_session("pod-b1".to_string(), "ctx-b");

    assert!(manager.has_pod_sessions_for_cluster("ctx-a"));
    assert!(manager.has_pod_sessions_for_cluster("ctx-b"));
    assert!(!manager.has_pod_sessions_for_cluster("ctx-c"));

    let mut closed = manager.close_pod_sessions_for_cluster("ctx-a");
    closed.sort();
    assert_eq!(closed, vec!["pod-a1".to_string(), "pod-a2".to_string()]);
    assert!(!manager.has_pod_sessions_for_cluster("ctx-a"));
    assert!(manager.has_pod_sessions_for_cluster("ctx-b"));
    assert!(manager.has_session("pod-b1"));
    assert!(manager.has_session("local-keep"));

    manager.close_all();
}
