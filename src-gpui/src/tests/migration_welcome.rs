use orbit_core::migration::{CURRENT_MIGRATION_SCHEMA_VERSION, MigrationMarker};

use super::*;

#[test]
fn test_summary_for_clean_migration_includes_counts_and_rollback_note() {
    let marker = MigrationMarker {
        schema_version: CURRENT_MIGRATION_SCHEMA_VERSION,
        migrated_at: "2026-01-01T00:00:00Z".to_string(),
        legacy_store_found: true,
        migrated_keys: vec!["themeMode".to_string(), "keyboardShortcuts".to_string()],
        reconciled_kubeconfigs: 2,
        warnings: Vec::new(),
    };

    let summary = build_migration_welcome_summary(&marker);
    assert!(!summary.has_warnings);
    assert!(summary.warnings.is_empty());
    assert!(summary.status_summary.contains("2 setting groups"));
    assert!(summary.status_summary.contains("2 custom kubeconfigs"));
    assert!(
        summary
            .detail_bullets
            .iter()
            .any(|b| b.contains("left untouched"))
    );
    assert!(
        summary
            .detail_bullets
            .iter()
            .any(|b| b.contains("themeMode, keyboardShortcuts"))
    );
}

#[test]
fn test_summary_for_migration_with_warnings_sets_warning_flag_and_lists_warnings() {
    let marker = MigrationMarker {
        schema_version: CURRENT_MIGRATION_SCHEMA_VERSION,
        migrated_at: "2026-01-01T00:00:00Z".to_string(),
        legacy_store_found: true,
        migrated_keys: Vec::new(),
        reconciled_kubeconfigs: 0,
        warnings: vec!["Failed to parse legacy store".to_string()],
    };

    let summary = build_migration_welcome_summary(&marker);
    assert!(summary.has_warnings);
    assert_eq!(summary.warnings, vec!["Failed to parse legacy store"]);
    assert!(summary.status_summary.contains("1 warning"));
}

#[test]
fn test_summary_for_legacy_store_found_with_zero_new_keys_still_renders_clean_message() {
    let marker = MigrationMarker {
        schema_version: CURRENT_MIGRATION_SCHEMA_VERSION,
        migrated_at: "2026-01-01T00:00:00Z".to_string(),
        legacy_store_found: true,
        migrated_keys: Vec::new(),
        reconciled_kubeconfigs: 0,
        warnings: Vec::new(),
    };

    let summary = build_migration_welcome_summary(&marker);
    assert!(!summary.has_warnings);
    assert!(summary.status_summary.contains("up to date"));
}
