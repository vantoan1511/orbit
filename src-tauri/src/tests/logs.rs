use super::*;
use kube::error::ErrorResponse;

#[test]
fn test_extract_waiting_container_message_matches() {
    let err = kube::Error::Api(ErrorResponse {
        status: "Failure".to_string(),
        message: "container \"guestbook\" in pod \"test-pod\" is waiting to start: trying and failing to pull image".to_string(),
        reason: "BadRequest".to_string(),
        code: 400,
    });

    let extracted = extract_waiting_container_message(&err);
    assert_eq!(
        extracted,
        Some("container \"guestbook\" in pod \"test-pod\" is waiting to start: trying and failing to pull image")
    );
}

#[test]
fn test_extract_waiting_container_message_ignores_other_api_errors() {
    let err = kube::Error::Api(ErrorResponse {
        status: "Failure".to_string(),
        message: "pods \"test-pod\" not found".to_string(),
        reason: "NotFound".to_string(),
        code: 404,
    });

    assert_eq!(extract_waiting_container_message(&err), None);
}

#[test]
fn test_extract_waiting_container_message_ignores_non_api_errors() {
    let err = kube::Error::Discovery(kube::error::DiscoveryError::MissingKind("Foo".into()));
    assert_eq!(extract_waiting_container_message(&err), None);
}

#[test]
fn test_log_filter_plain_text_include_and_exclude() {
    let include = LogFilter::from_params(Some("hello".to_string()), false, false)
        .expect("valid plain-text filter");
    assert!(include.matches("2026-11-29T12:00:00Z INFO hello world"));
    assert!(include.matches("2026-11-29T12:00:00.123456Z INFO HELLO world"));
    assert!(!include.matches("2026-11-29T12:00:00Z INFO goodbye world"));

    // Timestamp prefix must be stripped before matching
    let year_filter = LogFilter::from_params(Some("2026".to_string()), false, false)
        .expect("valid plain-text filter");
    assert!(!year_filter.matches("2026-11-29T12:00:00Z INFO hello"));
    assert!(year_filter.matches("2026-11-29T12:00:00Z INFO year 2026"));

    // Exclude mode inverts the match
    let exclude = LogFilter::from_params(Some("hello".to_string()), false, true)
        .expect("valid exclude filter");
    assert!(!exclude.matches("2026-11-29T12:00:00Z INFO hello world"));
    assert!(exclude.matches("2026-11-29T12:00:00Z INFO goodbye world"));
}

#[test]
fn test_log_filter_regex_include_and_exclude() {
    let include = LogFilter::from_params(Some("ERROR|WARN".to_string()), true, false)
        .expect("valid regex filter");
    assert!(include.matches("2026-11-29T12:00:00Z error failed to connect"));
    assert!(include.matches("2026-11-29T12:00:00Z WARN retrying"));
    assert!(!include.matches("2026-11-29T12:00:00Z INFO ok"));

    let exclude = LogFilter::from_params(Some("ERROR|WARN".to_string()), true, true)
        .expect("valid regex exclude filter");
    assert!(!exclude.matches("2026-11-29T12:00:00Z error failed to connect"));
    assert!(!exclude.matches("2026-11-29T12:00:00Z WARN retrying"));
    assert!(exclude.matches("2026-11-29T12:00:00Z INFO ok"));
}

#[test]
fn test_log_filter_invalid_regex_returns_none() {
    assert!(LogFilter::from_params(Some("[unclosed".to_string()), true, false).is_none());
    assert!(LogFilter::from_params(Some("   ".to_string()), false, false).is_none());
    assert!(LogFilter::from_params(None, false, false).is_none());
}
