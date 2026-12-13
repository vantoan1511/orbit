use super::*;
use std::path::PathBuf;
use uuid::Uuid;

fn temp_log_dir(prefix: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("orbit-logger-{prefix}-{}", Uuid::new_v4()));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

#[test]
fn test_rotating_file_appender_writes_and_rotates_on_date_change() {
    let dir = temp_log_dir("rotate");
    let appender = RotatingFileAppender::new(dir.clone(), 5, "2026-12-12".to_string()).unwrap();

    appender
        .write_with_date("2026-12-12", b"day-1-entry\n")
        .unwrap();
    assert!(dir.join("orbit.log").exists());
    assert_eq!(
        std::fs::read_to_string(dir.join("orbit.log")).unwrap(),
        "day-1-entry\n"
    );

    appender
        .write_with_date("2026-12-13", b"day-2-entry\n")
        .unwrap();
    let archive = dir.join("orbit.log.2026-12-12");
    assert!(archive.exists());
    assert_eq!(std::fs::read_to_string(archive).unwrap(), "day-1-entry\n");
    assert_eq!(
        std::fs::read_to_string(dir.join("orbit.log")).unwrap(),
        "day-2-entry\n"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_cleanup_old_logs_enforces_max_retention() {
    let dir = temp_log_dir("cleanup");
    std::fs::write(dir.join("orbit.log"), "active\n").unwrap();
    for day in 1..=6 {
        let name = format!("orbit.log.2026-12-0{day}");
        std::fs::write(dir.join(name), format!("archive {day}\n")).unwrap();
    }
    // Unrelated file should never be touched
    std::fs::write(dir.join("other.txt"), "keep\n").unwrap();

    // max_logs = 3 -> keep active + 2 newest archives (05, 06), remove 4 oldest (01..=04)
    let removed = cleanup_old_logs(&dir, 3);
    assert_eq!(removed, 4);
    assert!(dir.join("orbit.log").exists());
    assert!(dir.join("orbit.log.2026-12-06").exists());
    assert!(dir.join("orbit.log.2026-12-05").exists());
    assert!(!dir.join("orbit.log.2026-12-04").exists());
    assert!(dir.join("other.txt").exists());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_inspect_log_retention_counts_active_and_archives() {
    let dir = temp_log_dir("inspect");
    std::fs::write(dir.join("orbit.log"), "active\n").unwrap();
    std::fs::write(dir.join("orbit.log.2026-12-11"), "a1\n").unwrap();
    std::fs::write(dir.join("orbit.log.2026-12-12"), "a2\n").unwrap();
    std::fs::write(dir.join("unrelated.log"), "ignored\n").unwrap();

    let summary = inspect_log_retention(&dir);
    assert_eq!(summary.logs_dir, dir);
    assert_eq!(summary.active_log_path, dir.join("orbit.log"));
    assert_eq!(summary.total_files, 3);

    let _ = std::fs::remove_dir_all(&dir);
}
