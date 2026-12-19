use std::fs;
use std::path::PathBuf;

use super::*;

struct TempMigrationDir {
    root: PathBuf,
}

impl TempMigrationDir {
    fn new(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("orbit_migration_{}_{}", name, uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).expect("create temp migration dir");
        Self { root }
    }

    fn config_dir(&self) -> PathBuf {
        self.root.join("orbit")
    }

    fn legacy_store_path(&self) -> PathBuf {
        self.root.join("tauri").join(LEGACY_TAURI_STORE_FILENAME)
    }
}

impl Drop for TempMigrationDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn test_skips_when_migration_marker_already_current() {
    let tmp = TempMigrationDir::new("already_current");
    let config_dir = tmp.config_dir();
    fs::create_dir_all(&config_dir).expect("create config dir");

    let marker = MigrationMarker {
        schema_version: CURRENT_MIGRATION_SCHEMA_VERSION,
        migrated_at: "2026-01-01T00:00:00Z".to_string(),
        legacy_store_found: false,
        migrated_keys: Vec::new(),
        reconciled_kubeconfigs: 0,
        warnings: Vec::new(),
    };
    fs::write(
        config_dir.join(MIGRATION_MARKER_FILENAME),
        serde_json::to_string_pretty(&marker).expect("serialize marker"),
    )
    .expect("write marker");

    let paths = MigrationPaths {
        config_dir: config_dir.clone(),
        legacy_tauri_store: Some(tmp.legacy_store_path()),
    };

    let outcome = run_native_storage_migration_with_paths(&paths);
    assert_eq!(
        outcome,
        MigrationOutcome::AlreadyMigrated {
            schema_version: CURRENT_MIGRATION_SCHEMA_VERSION
        }
    );
    assert!(
        !config_dir.join("config.json").exists(),
        "config.json must not be created when already migrated"
    );
}

#[test]
fn test_missing_legacy_store_completes_cleanly_and_writes_marker() {
    let tmp = TempMigrationDir::new("missing_legacy");
    let config_dir = tmp.config_dir();
    let paths = MigrationPaths {
        config_dir: config_dir.clone(),
        legacy_tauri_store: Some(tmp.legacy_store_path()),
    };

    let outcome = run_native_storage_migration_with_paths(&paths);
    match outcome {
        MigrationOutcome::Completed(marker) => {
            assert_eq!(marker.schema_version, CURRENT_MIGRATION_SCHEMA_VERSION);
            assert!(!marker.legacy_store_found);
            assert!(marker.migrated_keys.is_empty());
            assert_eq!(marker.reconciled_kubeconfigs, 0);
            assert!(marker.warnings.is_empty());
            assert!(!marker.migrated_at.is_empty());
        }
        other => panic!("expected Completed, got {:?}", other),
    }

    let marker_path = config_dir.join(MIGRATION_MARKER_FILENAME);
    assert!(marker_path.exists(), "migration.json must be written");
    let persisted: MigrationMarker =
        serde_json::from_str(&fs::read_to_string(&marker_path).expect("read marker"))
            .expect("parse marker");
    assert_eq!(persisted.schema_version, CURRENT_MIGRATION_SCHEMA_VERSION);
}

#[test]
fn test_second_run_is_idempotent_noop() {
    let tmp = TempMigrationDir::new("idempotent");
    let paths = MigrationPaths {
        config_dir: tmp.config_dir(),
        legacy_tauri_store: Some(tmp.legacy_store_path()),
    };

    let first = run_native_storage_migration_with_paths(&paths);
    assert!(matches!(first, MigrationOutcome::Completed(_)));

    let second = run_native_storage_migration_with_paths(&paths);
    assert_eq!(
        second,
        MigrationOutcome::AlreadyMigrated {
            schema_version: CURRENT_MIGRATION_SCHEMA_VERSION
        }
    );
}

fn write_json_file(path: &std::path::Path, value: &serde_json::Value) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dir");
    }
    fs::write(
        path,
        serde_json::to_string_pretty(value).expect("serialize fixture"),
    )
    .expect("write fixture");
}

fn read_config_from_dir(config_dir: &std::path::Path) -> OrbitConfig {
    let raw = fs::read_to_string(config_dir.join("config.json")).expect("read config.json");
    serde_json::from_str(&raw).expect("parse config.json")
}

#[test]
fn test_migrates_appearance_and_shortcuts_without_overwriting_native() {
    let tmp = TempMigrationDir::new("appearance_and_shortcuts");
    let config_dir = tmp.config_dir();
    let legacy_path = tmp.legacy_store_path();

    // Existing native config already sets themeMode = "dark"
    write_json_file(
        &config_dir.join("config.json"),
        &serde_json::json!({
            "themeMode": "dark"
        }),
    );

    let legacy_payload = serde_json::json!({
        "orbit_appearance_preferences": serde_json::json!({
            "themeMode": "light",
            "accentColor": "emerald",
            "uiStyle": "paper",
            "semanticColors": {
                "preset": "colorblind",
                "success": "teal",
                "warning": "amber",
                "danger": "crimson",
                "info": "sky"
            }
        }).to_string(),
        "orbit_keyboard_shortcuts": serde_json::json!({
            "openSearch": "Ctrl+K"
        }).to_string()
    });
    write_json_file(&legacy_path, &legacy_payload);
    let legacy_bytes_before = fs::read(&legacy_path).expect("read legacy store before");

    let paths = MigrationPaths {
        config_dir: config_dir.clone(),
        legacy_tauri_store: Some(legacy_path.clone()),
    };

    let outcome = run_native_storage_migration_with_paths(&paths);
    match outcome {
        MigrationOutcome::Completed(marker) => {
            assert!(marker.legacy_store_found);
            assert!(marker.warnings.is_empty());
            assert!(!marker.migrated_keys.contains(&"themeMode".to_string()));
            assert!(marker.migrated_keys.contains(&"accentColor".to_string()));
            assert!(marker.migrated_keys.contains(&"uiStyle".to_string()));
            assert!(marker.migrated_keys.contains(&"semanticColors".to_string()));
            assert!(
                marker
                    .migrated_keys
                    .contains(&"keyboardShortcuts".to_string())
            );
        }
        other => panic!("expected Completed, got {:?}", other),
    }

    let config = read_config_from_dir(&config_dir);
    assert_eq!(config.theme_mode(), "dark");
    assert_eq!(config.accent_color(), "emerald");
    assert_eq!(config.ui_style(), "paper");
    assert_eq!(config.semantic_colors()["preset"], "colorblind");
    assert_eq!(
        config
            .keyboard_shortcuts()
            .get("openSearch")
            .map(String::as_str),
        Some("Ctrl+K")
    );

    let legacy_bytes_after = fs::read(&legacy_path).expect("read legacy store after");
    assert_eq!(
        legacy_bytes_before, legacy_bytes_after,
        "legacy orbit-settings.json must remain untouched"
    );
}

#[test]
fn test_legacy_theme_fallback_only_used_when_appearance_and_native_absent() {
    // 1. Underscore key fallback
    let tmp1 = TempMigrationDir::new("theme_fallback_underscore");
    write_json_file(
        &tmp1.legacy_store_path(),
        &serde_json::json!({
            "orbit_theme_preference": "light"
        }),
    );
    let outcome1 = run_native_storage_migration_with_paths(&MigrationPaths {
        config_dir: tmp1.config_dir(),
        legacy_tauri_store: Some(tmp1.legacy_store_path()),
    });
    assert!(matches!(outcome1, MigrationOutcome::Completed(_)));
    let config1 = read_config_from_dir(&tmp1.config_dir());
    assert_eq!(config1.theme_mode(), "light");

    // 2. Hyphen key fallback
    let tmp2 = TempMigrationDir::new("theme_fallback_hyphen");
    write_json_file(
        &tmp2.legacy_store_path(),
        &serde_json::json!({
            "orbit-theme-preference": "dark"
        }),
    );
    let outcome2 = run_native_storage_migration_with_paths(&MigrationPaths {
        config_dir: tmp2.config_dir(),
        legacy_tauri_store: Some(tmp2.legacy_store_path()),
    });
    assert!(matches!(outcome2, MigrationOutcome::Completed(_)));
    let config2 = read_config_from_dir(&tmp2.config_dir());
    assert_eq!(config2.theme_mode(), "dark");

    // 3. Invalid theme value ignored
    let tmp3 = TempMigrationDir::new("theme_fallback_invalid");
    write_json_file(
        &tmp3.legacy_store_path(),
        &serde_json::json!({
            "orbit_theme_preference": "neon"
        }),
    );
    let outcome3 = run_native_storage_migration_with_paths(&MigrationPaths {
        config_dir: tmp3.config_dir(),
        legacy_tauri_store: Some(tmp3.legacy_store_path()),
    });
    match outcome3 {
        MigrationOutcome::Completed(marker) => {
            assert!(marker.migrated_keys.is_empty());
        }
        other => panic!("expected Completed, got {:?}", other),
    }
    assert!(
        !tmp3.config_dir().join("config.json").exists(),
        "config.json should not be written when nothing valid was migrated"
    );
}

#[test]
fn test_migrates_table_preferences_and_cluster_filters_without_overwriting_native() {
    let tmp = TempMigrationDir::new("table_prefs");
    let config_dir = tmp.config_dir();
    let legacy_path = tmp.legacy_store_path();

    write_json_file(
        &config_dir.join("config.json"),
        &serde_json::json!({
            "tablePreferences": {
                "tables": {
                    "deployments": {
                        "pageSize": 200
                    }
                }
            }
        }),
    );

    let legacy_table_prefs = serde_json::json!({
        "tables": {
            "pods": {
                "rows": 50,
                "columns": [
                    { "field": "name", "visible": true },
                    { "field": "node", "visible": false }
                ]
            },
            "deployments": {
                "rows": 100
            }
        },
        "clusters": {
            "ctx-1": {
                "pods": {
                    "searchQuery": "nginx",
                    "selectedNamespace": ["prod", "staging"],
                    "extraFilters": {
                        "status": "Running"
                    }
                }
            }
        }
    });

    write_json_file(
        &legacy_path,
        &serde_json::json!({
            "orbit_table_filter_preferences": legacy_table_prefs.to_string()
        }),
    );

    let outcome = run_native_storage_migration_with_paths(&MigrationPaths {
        config_dir: config_dir.clone(),
        legacy_tauri_store: Some(legacy_path),
    });

    match outcome {
        MigrationOutcome::Completed(marker) => {
            assert!(marker.warnings.is_empty());
            assert!(
                marker
                    .migrated_keys
                    .contains(&"tablePreferences".to_string())
            );
            assert!(
                marker
                    .migrated_keys
                    .contains(&"selectedNamespacesByView".to_string())
            );
        }
        other => panic!("expected Completed, got {:?}", other),
    }

    let config = read_config_from_dir(&config_dir);
    let prefs = config.table_preferences();
    assert_eq!(
        prefs.tables.get("deployments").and_then(|t| t.page_size),
        Some(200),
        "existing native deployments pageSize must not be overwritten"
    );
    let pods_cfg = prefs
        .tables
        .get("pods")
        .expect("pods table config migrated");
    assert_eq!(pods_cfg.page_size, Some(50));
    assert_eq!(pods_cfg.hidden_columns, vec!["node".to_string()]);

    let ctx_pods = prefs
        .clusters
        .get("ctx-1")
        .and_then(|c| c.get("pods"))
        .expect("ctx-1 pods filter migrated");
    assert_eq!(ctx_pods.search_query, "nginx");
    assert_eq!(
        ctx_pods.extra_filters.get("status").map(String::as_str),
        Some("Running")
    );

    assert_eq!(
        config.selected_namespaces_for_cluster_view("ctx-1", "workloads-pods"),
        vec!["prod".to_string(), "staging".to_string()]
    );
}

#[test]
fn test_table_preferences_ignores_invalid_page_size_and_empty_entries() {
    let tmp = TempMigrationDir::new("table_prefs_invalid");
    let config_dir = tmp.config_dir();
    let legacy_path = tmp.legacy_store_path();

    write_json_file(
        &legacy_path,
        &serde_json::json!({
            "orbit_table_filter_preferences": {
                "tables": {
                    "pods": {
                        "rows": 999,
                        "columns": [
                            { "field": "name", "visible": true }
                        ]
                    }
                },
                "clusters": {
                    "ctx-1": {
                        "pods": {
                            "searchQuery": "   ",
                            "selectedNamespace": [],
                            "extraFilters": {}
                        }
                    }
                }
            }
        }),
    );

    let outcome = run_native_storage_migration_with_paths(&MigrationPaths {
        config_dir: config_dir.clone(),
        legacy_tauri_store: Some(legacy_path),
    });

    match outcome {
        MigrationOutcome::Completed(marker) => {
            assert!(marker.migrated_keys.is_empty());
            assert!(marker.warnings.is_empty());
        }
        other => panic!("expected Completed, got {:?}", other),
    }

    assert!(
        !config_dir.join("config.json").exists(),
        "empty/invalid table preferences must not pollute config.json"
    );
}

#[test]
fn test_migrates_legacy_cluster_workspace_tabs_and_maps_routes() {
    let tmp = TempMigrationDir::new("workspace_tabs");
    let config_dir = tmp.config_dir();
    let legacy_path = tmp.legacy_store_path();

    let legacy_tabs = serde_json::json!({
        "tabs": [
            { "id": "t1", "route": "dashboard", "path": "/" },
            { "id": "t2", "route": "workloads", "path": "/workloads", "query": { "tab": "pods" } },
            { "id": "t3", "route": "network", "path": "/network", "query": { "tab": "ingresses" } },
            { "id": "t4", "route": "logs", "path": "/logs" }
        ],
        "activeTabId": "t2"
    });

    write_json_file(
        &legacy_path,
        &serde_json::json!({
            "orbit_app_tabs_ctx-prod": legacy_tabs.to_string()
        }),
    );

    let outcome = run_native_storage_migration_with_paths(&MigrationPaths {
        config_dir: config_dir.clone(),
        legacy_tauri_store: Some(legacy_path),
    });

    match outcome {
        MigrationOutcome::Completed(marker) => {
            assert!(marker.warnings.is_empty());
            assert!(marker.migrated_keys.contains(&"workspaceTabs".to_string()));
        }
        other => panic!("expected Completed, got {:?}", other),
    }

    let config = read_config_from_dir(&config_dir);
    let tabs = config
        .workspace_tabs_for_cluster("ctx-prod")
        .expect("workspace tabs for ctx-prod migrated");
    assert_eq!(
        tabs.open_tabs,
        vec![
            "core-overview".to_string(),
            "workloads-pods".to_string(),
            "network-ingresses".to_string(),
        ]
    );
    assert_eq!(tabs.active_tab.as_deref(), Some("workloads-pods"));
}

#[test]
fn test_does_not_overwrite_existing_native_workspace_tabs_for_cluster() {
    let tmp = TempMigrationDir::new("workspace_tabs_no_overwrite");
    let config_dir = tmp.config_dir();
    let legacy_path = tmp.legacy_store_path();

    write_json_file(
        &config_dir.join("config.json"),
        &serde_json::json!({
            "workspaceTabs": {
                "ctx-prod": {
                    "openTabs": ["core-nodes"],
                    "activeTab": "core-nodes"
                }
            }
        }),
    );

    write_json_file(
        &legacy_path,
        &serde_json::json!({
            "orbit_app_tabs_ctx-prod": {
                "tabs": [{ "id": "t1", "route": "dashboard", "path": "/" }],
                "activeTabId": "t1"
            },
            "orbit_app_tabs_ctx-staging": {
                "tabs": [
                    { "id": "s1", "route": "configmaps-secrets", "path": "/config", "query": { "tab": "secrets" } }
                ],
                "activeTabId": "s1"
            }
        }),
    );

    let outcome = run_native_storage_migration_with_paths(&MigrationPaths {
        config_dir: config_dir.clone(),
        legacy_tauri_store: Some(legacy_path),
    });
    assert!(matches!(outcome, MigrationOutcome::Completed(_)));

    let config = read_config_from_dir(&config_dir);
    let prod = config
        .workspace_tabs_for_cluster("ctx-prod")
        .expect("existing prod tabs preserved");
    assert_eq!(prod.open_tabs, vec!["core-nodes".to_string()]);
    assert_eq!(prod.active_tab.as_deref(), Some("core-nodes"));

    let staging = config
        .workspace_tabs_for_cluster("ctx-staging")
        .expect("staging tabs migrated");
    assert_eq!(staging.open_tabs, vec!["config-secrets".to_string()]);
    assert_eq!(staging.active_tab.as_deref(), Some("config-secrets"));
}

#[test]
fn test_reconciles_kubeconfigs_dir_and_snake_case_config_aliases() {
    let tmp = TempMigrationDir::new("reconcile_kubeconfigs");
    let config_dir = tmp.config_dir();
    let kubeconfigs_dir = config_dir.join("kubeconfigs");
    fs::create_dir_all(&kubeconfigs_dir).expect("create kubeconfigs dir");

    write_json_file(
        &config_dir.join("config.json"),
        &serde_json::json!({
            "custom_kubeconfig_paths": ["/existing/a.yaml"],
            "max_log_files": 20
        }),
    );

    let imported_yaml = kubeconfigs_dir.join("imported.yaml");
    fs::write(&imported_yaml, "apiVersion: v1\nkind: Config\n").expect("write imported.yaml");
    fs::write(kubeconfigs_dir.join("ignored.txt"), "not a kubeconfig").expect("write ignored.txt");

    let outcome = run_native_storage_migration_with_paths(&MigrationPaths {
        config_dir: config_dir.clone(),
        legacy_tauri_store: Some(tmp.legacy_store_path()),
    });

    match outcome {
        MigrationOutcome::Completed(marker) => {
            assert!(marker.warnings.is_empty());
            assert_eq!(marker.reconciled_kubeconfigs, 1);
            assert!(
                marker
                    .migrated_keys
                    .contains(&"customKubeconfigPaths".to_string())
            );
            assert!(marker.migrated_keys.contains(&"maxLogFiles".to_string()));
        }
        other => panic!("expected Completed, got {:?}", other),
    }

    let config = read_config_from_dir(&config_dir);
    assert_eq!(config.max_log_files(), 20);
    assert!(!config.values.contains_key("max_log_files"));
    assert!(!config.values.contains_key("custom_kubeconfig_paths"));

    let expected_imported = OrbitConfig::normalize_path(&imported_yaml.to_string_lossy());
    let paths = config.custom_kubeconfig_paths();
    assert_eq!(paths.len(), 2);
    assert!(paths.iter().any(|p| p == "/existing/a.yaml"));
    assert!(
        paths
            .iter()
            .any(|p| p.eq_ignore_ascii_case(&expected_imported))
    );
    assert!(!paths.iter().any(|p| p.contains("ignored.txt")));
}

#[test]
fn test_corrupt_legacy_store_is_handled_gracefully_with_warning() {
    let tmp = TempMigrationDir::new("corrupt_legacy");
    let config_dir = tmp.config_dir();
    let legacy_path = tmp.legacy_store_path();
    fs::create_dir_all(legacy_path.parent().expect("parent")).expect("create tauri dir");
    fs::write(&legacy_path, "{not valid json").expect("write corrupt legacy store");

    let outcome = run_native_storage_migration_with_paths(&MigrationPaths {
        config_dir: config_dir.clone(),
        legacy_tauri_store: Some(legacy_path),
    });

    match outcome {
        MigrationOutcome::Completed(marker) => {
            assert!(marker.legacy_store_found);
            assert!(
                !marker.warnings.is_empty(),
                "corrupt legacy store should record a warning"
            );
        }
        other => panic!("expected Completed, got {:?}", other),
    }

    assert!(
        config_dir.join(MIGRATION_MARKER_FILENAME).exists(),
        "migration.json must still be written"
    );
}

#[test]
fn test_corrupt_native_config_is_never_overwritten() {
    let tmp = TempMigrationDir::new("corrupt_native");
    let config_dir = tmp.config_dir();
    let legacy_path = tmp.legacy_store_path();
    fs::create_dir_all(&config_dir).expect("create config dir");

    let corrupt_bytes = b"<<<corrupt>>>".to_vec();
    let config_path = config_dir.join("config.json");
    fs::write(&config_path, &corrupt_bytes).expect("write corrupt native config");

    write_json_file(
        &legacy_path,
        &serde_json::json!({
            "orbit_theme_preference": "light"
        }),
    );

    let outcome = run_native_storage_migration_with_paths(&MigrationPaths {
        config_dir: config_dir.clone(),
        legacy_tauri_store: Some(legacy_path),
    });

    match outcome {
        MigrationOutcome::Completed(marker) => {
            assert!(marker.legacy_store_found);
            assert!(
                !marker.warnings.is_empty(),
                "corrupt native config should record a warning"
            );
        }
        other => panic!("expected Completed, got {:?}", other),
    }

    assert_eq!(
        fs::read(&config_path).expect("read config.json after"),
        corrupt_bytes,
        "corrupt native config.json must never be overwritten"
    );
}

#[test]
fn test_failed_config_persist_does_not_write_migration_marker() {
    let tmp = TempMigrationDir::new("config_persist_fail");
    let config_dir = tmp.config_dir();
    let legacy_path = tmp.legacy_store_path();
    fs::create_dir_all(&config_dir).expect("create config dir");

    let config_path = config_dir.join("config.json");
    write_json_file(&config_path, &serde_json::json!({}));

    // Make config.json read-only so loading succeeds, migration attempts to persist,
    // and atomic rename over the read-only file fails on Windows (or skip assertion if OS allows rename).
    let mut perms = fs::metadata(&config_path)
        .expect("config metadata")
        .permissions();
    perms.set_readonly(true);
    fs::set_permissions(&config_path, perms).expect("set readonly");

    write_json_file(
        &legacy_path,
        &serde_json::json!({
            "orbit_theme_preference": "light"
        }),
    );

    let outcome = run_native_storage_migration_with_paths(&MigrationPaths {
        config_dir: config_dir.clone(),
        legacy_tauri_store: Some(legacy_path),
    });

    // Restore writable permission so TempMigrationDir drop can clean up cleanly.
    let mut writable = fs::metadata(&config_path)
        .expect("config metadata")
        .permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    writable.set_readonly(false);
    let _ = fs::set_permissions(&config_path, writable);

    if let MigrationOutcome::Completed(marker) = outcome {
        if !marker.warnings.is_empty() {
            assert!(
                marker.migrated_keys.is_empty(),
                "unpersisted keys must not be reported as migrated"
            );
            assert!(
                !config_dir.join(MIGRATION_MARKER_FILENAME).exists(),
                "migration.json must not be written when persisting config.json failed"
            );
        }
    } else {
        panic!("expected Completed, got {:?}", outcome);
    }
}

#[test]
fn test_fast_path_already_migrated_skips_legacy_store_and_preserves_files() {
    let tmp = TempMigrationDir::new("fast_path_already_migrated");
    let config_dir = tmp.config_dir();
    let legacy_path = tmp.legacy_store_path();
    fs::create_dir_all(&config_dir).expect("create config dir");
    fs::create_dir_all(legacy_path.parent().expect("legacy parent")).expect("create legacy dir");

    let marker_path = config_dir.join(MIGRATION_MARKER_FILENAME);
    let marker_raw = r#"{"schemaVersion":1}"#;
    fs::write(&marker_path, marker_raw).expect("write minimal marker");

    let config_path = config_dir.join("config.json");
    let config_raw = r#"{"themeMode":"light"}"#;
    fs::write(&config_path, config_raw).expect("write config");

    // Corrupt legacy store must never be read on the fast path.
    fs::write(&legacy_path, "{corrupt legacy json").expect("write corrupt legacy store");

    let outcome = run_native_storage_migration_with_paths(&MigrationPaths {
        config_dir: config_dir.clone(),
        legacy_tauri_store: Some(legacy_path),
    });
    assert_eq!(
        outcome,
        MigrationOutcome::AlreadyMigrated {
            schema_version: CURRENT_MIGRATION_SCHEMA_VERSION
        }
    );

    let in_dir_outcome = run_native_storage_migration_in_dir(&config_dir);
    assert_eq!(
        in_dir_outcome,
        MigrationOutcome::AlreadyMigrated {
            schema_version: CURRENT_MIGRATION_SCHEMA_VERSION
        }
    );

    assert_eq!(
        fs::read_to_string(&marker_path).expect("read marker"),
        marker_raw
    );
    assert_eq!(
        fs::read_to_string(&config_path).expect("read config"),
        config_raw
    );
}

#[test]
fn test_marker_has_legacy_migration_activity_false_for_fresh_install() {
    let marker = MigrationMarker {
        schema_version: CURRENT_MIGRATION_SCHEMA_VERSION,
        migrated_at: "2026-01-01T00:00:00Z".to_string(),
        legacy_store_found: false,
        migrated_keys: Vec::new(),
        reconciled_kubeconfigs: 0,
        warnings: Vec::new(),
    };
    assert!(!marker.has_legacy_migration_activity());
}

#[test]
fn test_marker_has_legacy_migration_activity_true_when_any_signal_present() {
    let base = MigrationMarker {
        schema_version: CURRENT_MIGRATION_SCHEMA_VERSION,
        migrated_at: "2026-01-01T00:00:00Z".to_string(),
        legacy_store_found: false,
        migrated_keys: Vec::new(),
        reconciled_kubeconfigs: 0,
        warnings: Vec::new(),
    };

    let mut with_legacy_store = base.clone();
    with_legacy_store.legacy_store_found = true;
    assert!(with_legacy_store.has_legacy_migration_activity());

    let mut with_keys = base.clone();
    with_keys.migrated_keys.push("themeMode".to_string());
    assert!(with_keys.has_legacy_migration_activity());

    let mut with_kubeconfigs = base.clone();
    with_kubeconfigs.reconciled_kubeconfigs = 1;
    assert!(with_kubeconfigs.has_legacy_migration_activity());

    let mut with_warnings = base;
    with_warnings.warnings.push("corrupt legacy store".to_string());
    assert!(with_warnings.has_legacy_migration_activity());
}

#[test]
fn test_read_migration_marker_roundtrips_and_handles_missing_or_corrupt() {
    let tmp = TempMigrationDir::new("read_marker");
    let config_dir = tmp.config_dir();
    fs::create_dir_all(&config_dir).expect("create config dir");

    assert_eq!(read_migration_marker(&config_dir), None);

    fs::write(config_dir.join(MIGRATION_MARKER_FILENAME), "{not json").expect("write corrupt");
    assert_eq!(read_migration_marker(&config_dir), None);

    let _ = fs::remove_file(config_dir.join(MIGRATION_MARKER_FILENAME));
    let legacy_path = tmp.legacy_store_path();
    write_json_file(
        &legacy_path,
        &serde_json::json!({ "orbit_theme_preference": "light" }),
    );
    let outcome = run_native_storage_migration_with_paths(&MigrationPaths {
        config_dir: config_dir.clone(),
        legacy_tauri_store: Some(legacy_path),
    });
    let expected = match outcome {
        MigrationOutcome::Completed(marker) => marker,
        other => panic!("expected Completed, got {:?}", other),
    };

    assert_eq!(read_migration_marker(&config_dir), Some(expected));
}

#[test]
fn test_map_legacy_tab_to_view_id_handles_route_only_and_empty_tabs() {
    assert_eq!(map_legacy_tab_to_view_id("nodes", "", None), Some("core-nodes"));
    assert_eq!(map_legacy_tab_to_view_id("nodes", "/", None), Some("core-nodes"));
    assert_eq!(map_legacy_tab_to_view_id("settings", "/", None), Some("settings"));
    let pods_query = serde_json::json!({ "tab": "pods" });
    assert_eq!(
        map_legacy_tab_to_view_id("workloads", "", pods_query.as_object()),
        Some("workloads-pods")
    );
    assert_eq!(map_legacy_tab_to_view_id("", "/", None), Some("core-overview"));
    assert_eq!(map_legacy_tab_to_view_id("dashboard", "", None), Some("core-overview"));
    assert_eq!(map_legacy_tab_to_view_id("", "", None), None);
}
