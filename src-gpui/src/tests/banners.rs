use gpui::component::alert::AlertVariant;
use orbit_core::updater::{StagedUpdate, UpdateArtifactKind, VerificationMode};

use super::*;

#[test]
fn test_workspace_banner_variant_maps_to_gpui_kit_alert_variant() {
    assert_eq!(
        WorkspaceBannerVariant::Info.to_alert_variant(),
        AlertVariant::Info
    );
    assert_eq!(
        WorkspaceBannerVariant::Success.to_alert_variant(),
        AlertVariant::Success
    );
    assert_eq!(
        WorkspaceBannerVariant::Warning.to_alert_variant(),
        AlertVariant::Warning
    );
    assert_eq!(
        WorkspaceBannerVariant::Error.to_alert_variant(),
        AlertVariant::Error
    );
}

#[test]
fn test_session_dismissal_hides_banner_without_returning_persist_id() {
    let mut state = WorkspaceBannerState::default();
    state.upsert(kubeconfig_error_banner("Failed to load kubeconfig"));
    assert_eq!(state.visible_banners().len(), 1);

    let persist_id = state.dismiss(KUBECONFIG_ERROR_BANNER_ID);
    assert_eq!(persist_id, None);
    assert!(state.is_dismissed(KUBECONFIG_ERROR_BANNER_ID));
    assert!(state.visible_banners().is_empty());
}

fn persisted_banner(id: &str) -> WorkspaceBanner {
    WorkspaceBanner {
        id: id.to_string(),
        variant: WorkspaceBannerVariant::Info,
        message: "Notice".to_string(),
        closable: true,
        persistence: BannerPersistence::Persisted,
    }
}

#[test]
fn test_persisted_dismissal_hides_banner_and_returns_id_for_storage() {
    let mut state = WorkspaceBannerState::default();
    let banner = persisted_banner("notice-v0.21.0");
    let banner_id = banner.id.clone();
    state.upsert(banner);
    assert_eq!(state.visible_banners().len(), 1);

    let persist_id = state.dismiss(&banner_id);
    assert_eq!(persist_id, Some(banner_id.clone()));
    assert!(state.is_dismissed(&banner_id));
    assert!(state.visible_banners().is_empty());
}

#[test]
fn test_hydrated_persisted_dismissals_suppress_reupserted_banner() {
    let mut state = WorkspaceBannerState::from_persisted(["notice-v0.21.0".to_string()]);
    state.upsert(persisted_banner("notice-v0.21.0"));

    assert!(state.is_dismissed("notice-v0.21.0"));
    assert!(state.visible_banners().is_empty());
}

#[test]
fn test_reset_session_dismissal_allows_new_kubeconfig_error_to_reappear() {
    let mut state = WorkspaceBannerState::default();
    state.upsert(kubeconfig_error_banner("First error"));
    assert_eq!(state.dismiss(KUBECONFIG_ERROR_BANNER_ID), None);
    assert!(state.visible_banners().is_empty());

    state.reset_session_dismissal(KUBECONFIG_ERROR_BANNER_ID);
    state.upsert(kubeconfig_error_banner("Second error"));
    let visible = state.visible_banners();
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].message, "Second error");
}

#[test]
fn test_build_workspace_banner_alert_uses_gpui_kit_alert_with_banner_and_close() {
    let variants = [
        WorkspaceBannerVariant::Info,
        WorkspaceBannerVariant::Success,
        WorkspaceBannerVariant::Warning,
        WorkspaceBannerVariant::Error,
    ];

    for variant in variants {
        let banner = WorkspaceBanner {
            id: format!("test-{variant:?}"),
            variant,
            message: format!("Banner message for {variant:?}"),
            closable: true,
            persistence: BannerPersistence::SessionOnly,
        };
        let _alert = crate::OrbitShell::build_workspace_banner_alert(
            &banner,
            Some(Box::new(|_event, _window, _cx| {})),
        );
    }

    let non_closable = WorkspaceBanner {
        id: "non-closable".to_string(),
        variant: WorkspaceBannerVariant::Info,
        message: "Sticky notice".to_string(),
        closable: false,
        persistence: BannerPersistence::SessionOnly,
    };
    let _alert = crate::OrbitShell::build_workspace_banner_alert(&non_closable, None);
}

fn staged_update(version: &str) -> StagedUpdate {
    StagedUpdate {
        version: version.to_string(),
        asset_name: format!("orbit-{version}-windows-x64.exe"),
        artifact_kind: UpdateArtifactKind::Binary,
        staged_path: std::path::PathBuf::from("orbit.exe"),
        sha256: "abc".to_string(),
        verification_mode: VerificationMode::Sha256,
    }
}

#[test]
fn restart_action_ignored_while_applying_or_when_nothing_staged() {
    let mut update = AppUpdateState::default();
    assert!(update.staged_version().is_none());
    assert!(update.begin_apply().is_none());

    update.set_staged(staged_update("0.21.0"));
    assert_eq!(update.staged_version(), Some("0.21.0"));
    assert!(!update.is_applying());
    assert!(update.begin_apply().is_some());
    assert!(update.is_applying());
    assert!(update.begin_apply().is_none());

    update.apply_failed(false);
    assert!(!update.is_applying());
    assert!(update.begin_apply().is_some());

    // Post-swap relaunch failure consumes staged artifact so retry cannot run on a moved file.
    update.apply_failed(true);
    assert!(update.staged_version().is_none());
    assert!(!update.is_applying());
    assert!(update.begin_apply().is_none());
}

#[test]
fn app_update_apply_failed_event_maps_to_notification() {
    let pre_swap = crate::state::ClusterBridgeEvent::AppUpdateApplyFailed {
        message: "access denied".to_string(),
        binary_replaced: false,
    };
    let (severity, title, msg) = crate::shell::coordinator::notification_from_bridge_event(&pre_swap)
        .expect("pre-swap failure produces notification");
    assert_eq!(severity, crate::components::NotificationSeverity::Error);
    assert_eq!(title, "Update Failed");
    assert_eq!(msg, "access denied");

    let post_swap = crate::state::ClusterBridgeEvent::AppUpdateApplyFailed {
        message: "spawn failed".to_string(),
        binary_replaced: true,
    };
    let (severity, title, msg) =
        crate::shell::coordinator::notification_from_bridge_event(&post_swap)
            .expect("post-swap relaunch failure produces notification");
    assert_eq!(severity, crate::components::NotificationSeverity::Warning);
    assert_eq!(title, "Restart Required");
    assert!(msg.contains("spawn failed"));
    assert!(msg.contains("restart Orbit manually"));
}

#[test]
fn app_update_state_deduplicates_concurrent_checks_and_transitions_cleanly() {
    let mut update = AppUpdateState::default();
    assert_eq!(update.check_status(), &AppUpdateCheckStatus::Idle);
    assert!(!update.is_checking());

    assert!(update.begin_check());
    assert_eq!(update.check_status(), &AppUpdateCheckStatus::Checking);
    assert!(update.is_checking());
    assert!(!update.begin_check());

    update.set_downloading("1.2.0".to_string());
    assert_eq!(
        update.check_status(),
        &AppUpdateCheckStatus::Downloading("1.2.0".to_string())
    );
    assert!(update.is_checking());
    assert!(!update.begin_check());

    update.set_staged(staged_update("1.2.0"));
    assert_eq!(update.staged_version(), Some("1.2.0"));
    assert_eq!(update.check_status(), &AppUpdateCheckStatus::Idle);
    assert!(!update.is_checking());

    assert!(update.begin_apply().is_some());
    assert!(!update.begin_check());

    update.apply_failed(false);
    assert!(update.begin_check());
    update.set_up_to_date();
    assert_eq!(update.check_status(), &AppUpdateCheckStatus::UpToDate);
    assert!(!update.is_checking());

    assert!(update.begin_check());
    update.set_check_failed("HTTP 403 Forbidden".to_string());
    assert_eq!(
        update.check_status(),
        &AppUpdateCheckStatus::Failed("HTTP 403 Forbidden".to_string())
    );
    assert!(!update.is_checking());

    // Retry is permitted after a failed check.
    assert!(update.begin_check());
    assert_eq!(update.check_status(), &AppUpdateCheckStatus::Checking);
}

#[test]
fn app_update_check_events_emit_notifications_only_for_manual_checks() {
    let auto_up_to_date = crate::state::ClusterBridgeEvent::AppUpdateUpToDate {
        current_version: "1.0.2".to_string(),
        manual: false,
    };
    assert!(
        crate::shell::coordinator::notification_from_bridge_event(&auto_up_to_date).is_none()
    );

    let manual_up_to_date = crate::state::ClusterBridgeEvent::AppUpdateUpToDate {
        current_version: "1.0.2".to_string(),
        manual: true,
    };
    let (severity, title, msg) =
        crate::shell::coordinator::notification_from_bridge_event(&manual_up_to_date)
            .expect("manual up-to-date produces Info toast");
    assert_eq!(severity, crate::components::NotificationSeverity::Info);
    assert_eq!(title, "Up to Date");
    assert_eq!(msg, "Orbit v1.0.2 is the latest version.");

    let auto_ready = crate::state::ClusterBridgeEvent::AppUpdateReady {
        staged: staged_update("1.2.0"),
        manual: false,
    };
    assert!(crate::shell::coordinator::notification_from_bridge_event(&auto_ready).is_none());

    let manual_ready = crate::state::ClusterBridgeEvent::AppUpdateReady {
        staged: staged_update("1.2.0"),
        manual: true,
    };
    let (severity, title, msg) =
        crate::shell::coordinator::notification_from_bridge_event(&manual_ready)
            .expect("manual ready produces Info toast");
    assert_eq!(severity, crate::components::NotificationSeverity::Info);
    assert_eq!(title, "Update Ready");
    assert_eq!(
        msg,
        "Orbit v1.2.0 has been downloaded and is ready to install."
    );

    let auto_failed = crate::state::ClusterBridgeEvent::AppUpdateCheckFailed {
        message: "rate limited".to_string(),
        manual: false,
    };
    assert!(crate::shell::coordinator::notification_from_bridge_event(&auto_failed).is_none());

    let manual_failed = crate::state::ClusterBridgeEvent::AppUpdateCheckFailed {
        message: "rate limited".to_string(),
        manual: true,
    };
    let (severity, title, msg) =
        crate::shell::coordinator::notification_from_bridge_event(&manual_failed)
            .expect("manual failure produces Error toast");
    assert_eq!(severity, crate::components::NotificationSeverity::Error);
    assert_eq!(title, "Update Check Failed");
    assert_eq!(msg, "rate limited");
}

fn sample_migration_marker(legacy_store_found: bool) -> orbit_core::migration::MigrationMarker {
    orbit_core::migration::MigrationMarker {
        schema_version: orbit_core::migration::CURRENT_MIGRATION_SCHEMA_VERSION,
        migrated_at: "2026-01-01T00:00:00Z".to_string(),
        legacy_store_found,
        migrated_keys: if legacy_store_found {
            vec!["themeMode".to_string(), "accentColor".to_string()]
        } else {
            Vec::new()
        },
        reconciled_kubeconfigs: 0,
        warnings: Vec::new(),
    }
}

#[test]
fn test_migration_welcome_state_hidden_for_fresh_install_and_already_dismissed() {
    let config = orbit_core::config::OrbitConfig::default();
    let fresh = MigrationWelcomeState::from_startup(Some(sample_migration_marker(false)), &config);
    assert!(!fresh.is_open());
    assert!(!fresh.is_dismissed());

    let missing = MigrationWelcomeState::from_startup(None, &config);
    assert!(!missing.is_open());

    let mut dismissed_cfg = orbit_core::config::OrbitConfig::default();
    dismissed_cfg
        .set_banner_dismissed(NATIVE_MIGRATION_WELCOME_ID)
        .expect("dismiss banner");
    let already_dismissed =
        MigrationWelcomeState::from_startup(Some(sample_migration_marker(true)), &dismissed_cfg);
    assert!(!already_dismissed.is_open());
    assert!(already_dismissed.is_dismissed());
}

#[test]
fn test_migration_welcome_state_opens_for_upgraded_user_and_dismisses_idempotently() {
    let config = orbit_core::config::OrbitConfig::default();
    let mut state =
        MigrationWelcomeState::from_startup(Some(sample_migration_marker(true)), &config);
    assert!(state.is_open());
    assert!(!state.is_dismissed());

    assert_eq!(
        state.dismiss(),
        Some(NATIVE_MIGRATION_WELCOME_ID.to_string())
    );
    assert!(!state.is_open());
    assert!(state.is_dismissed());
    assert_eq!(state.dismiss(), None);
}

#[test]
fn test_workspace_tab_migration_welcome_is_ephemeral_and_reported_on_close() {
    let tab = crate::navigation::WorkspaceTab::MigrationWelcome;
    assert!(tab.is_ephemeral());
    assert!(!tab.supports_namespace_filter());
    assert_eq!(tab.tab_id(), "migration-welcome");
    assert_eq!(tab.label(), "What's New in 1.0.0");

    let mut tabs = crate::state::WorkspaceTabsState::new();
    tabs.activate_cluster("prod");
    tabs.open_tab(tab.clone());
    assert!(tabs.open_tabs().contains(&tab));

    let closed = tabs.close_tab(tab);
    assert!(closed.migration_welcome);
}

#[test]
fn whats_new_fresh_install_does_not_open_and_stamps_version() {
    let config = orbit_core::config::OrbitConfig::default();
    let (state, silent_persist) = WhatsNewState::from_startup("0.21.0", &config, false);
    assert!(!state.is_open());
    assert_eq!(silent_persist.as_deref(), Some("0.21.0"));
    assert_eq!(state.status(), &WhatsNewLoadStatus::Idle);
}

#[test]
fn whats_new_same_version_does_not_open() {
    let mut config = orbit_core::config::OrbitConfig::default();
    config.set_last_seen_version_in_memory("0.21.0");
    let (state, silent_persist) = WhatsNewState::from_startup("0.21.0", &config, false);
    assert!(!state.is_open());
    assert_eq!(state.previous_version(), None);
    assert_eq!(silent_persist, None);
}

#[test]
fn whats_new_upgrade_opens_tab_and_starts_loading() {
    let mut config = orbit_core::config::OrbitConfig::default();
    config.set_last_seen_version_in_memory("0.20.3");
    let (state, silent_persist) = WhatsNewState::from_startup("0.21.0", &config, false);
    assert!(state.is_open());
    assert_eq!(silent_persist, None);
    assert_eq!(state.current_version(), "0.21.0");
    assert_eq!(state.previous_version(), Some("0.20.3"));
    assert_eq!(state.status(), &WhatsNewLoadStatus::Loading);
    assert_eq!(state.request_seq(), 1);
}

#[test]
fn whats_new_suppressed_when_migration_welcome_open() {
    let mut config = orbit_core::config::OrbitConfig::default();
    config.set_last_seen_version_in_memory("0.20.9");
    let (state, silent_persist) = WhatsNewState::from_startup("1.0.0", &config, true);
    assert!(!state.is_open());
    assert_eq!(silent_persist.as_deref(), Some("1.0.0"));
}

#[test]
fn whats_new_dismiss_is_idempotent_and_returns_version_once() {
    let mut config = orbit_core::config::OrbitConfig::default();
    config.set_last_seen_version_in_memory("0.20.3");
    let (mut state, _) = WhatsNewState::from_startup("0.21.0", &config, false);

    assert_eq!(state.dismiss().as_deref(), Some("0.21.0"));
    assert!(!state.is_open());
    assert_eq!(state.dismiss(), None);
}

#[test]
fn whats_new_apply_loaded_ignores_stale_request_seq() {
    let mut config = orbit_core::config::OrbitConfig::default();
    config.set_last_seen_version_in_memory("0.20.3");
    let (mut state, _) = WhatsNewState::from_startup("0.21.0", &config, false);
    let seq2 = state.retry_load();
    assert_eq!(seq2, 2);

    assert!(!state.apply_loaded(1, Some("stale notes".to_string())));
    assert_eq!(state.status(), &WhatsNewLoadStatus::Loading);

    assert!(state.apply_loaded(2, Some("  ## Highlights\n- Fresh  ".to_string())));
    assert_eq!(
        state.status(),
        &WhatsNewLoadStatus::Loaded("## Highlights\n- Fresh".to_string())
    );
}

#[test]
fn whats_new_open_manual_reuses_loaded_notes_and_fetches_when_idle_or_unavailable() {
    let mut config = orbit_core::config::OrbitConfig::default();
    config.set_last_seen_version_in_memory("0.21.0");
    let (mut state, _) = WhatsNewState::from_startup("0.21.0", &config, false);

    let seq1 = state.open_manual().expect("idle triggers fetch");
    assert!(state.is_open());
    assert_eq!(state.status(), &WhatsNewLoadStatus::Loading);

    assert!(state.apply_loaded(seq1, None));
    assert_eq!(state.status(), &WhatsNewLoadStatus::Unavailable);

    let seq2 = state.open_manual().expect("unavailable triggers fetch");
    assert_eq!(seq2, seq1 + 1);
    assert!(state.apply_loaded(seq2, Some("## Notes".to_string())));

    assert_eq!(state.open_manual(), None);
    assert!(state.is_open());
}

#[test]
fn whats_new_tab_metadata() {
    let tab = crate::navigation::WorkspaceTab::WhatsNew("0.21.0".to_string());
    assert!(tab.is_ephemeral());
    assert!(!tab.supports_namespace_filter());
    assert_eq!(tab.tab_id(), "whats-new");
    assert_eq!(tab.label(), "What's new in 0.21.0");

    let mut tabs = crate::state::WorkspaceTabsState::new();
    tabs.activate_cluster("prod");
    tabs.open_tab(tab.clone());
    assert!(tabs.open_tabs().contains(&tab));

    let closed = tabs.close_tab(tab);
    assert!(closed.whats_new);
}

#[test]
fn test_active_context_removed_banner_is_closable_warning_and_session_only() {
    let banner = active_context_removed_banner("prod-eks");
    assert_eq!(banner.id, ACTIVE_CONTEXT_REMOVED_BANNER_ID);
    assert_eq!(banner.variant, WorkspaceBannerVariant::Warning);
    assert!(banner.closable);
    assert_eq!(banner.persistence, BannerPersistence::SessionOnly);
    assert!(banner.message.contains("prod-eks"));
}

fn live_sync_cluster_info(id: &str) -> orbit_core::kubernetes::models::ClusterInfo {
    orbit_core::kubernetes::models::ClusterInfo {
        id: id.to_string(),
        name: id.to_string(),
        status: "healthy".to_string(),
        alias: None,
        tags: Vec::new(),
        color: None,
        description: None,
        server_url: Some(format!("https://{id}.example.com")),
        safe_mode: false,
    }
}

fn live_sync_profile(ctx: &str) -> orbit_core::kubernetes::models::UserProfileInfo {
    orbit_core::kubernetes::models::UserProfileInfo {
        active_context: Some(ctx.to_string()),
        user_name: Some("user".to_string()),
        cluster_name: Some(ctx.to_string()),
        auth_type: "Token".to_string(),
        server_url: Some(format!("https://{ctx}.example.com")),
        kubeconfig_paths: Vec::new(),
        k8s_version: Some("v1.31.0".to_string()),
    }
}

#[test]
fn test_live_sync_healthy_refresh_resyncs_watchers_and_preserves_tabs() {
    let mut state = crate::state::ClusterSwitcherState::default();
    state.clusters = vec![live_sync_cluster_info("prod")];
    state.active_cluster_id = Some("prod".to_string());
    state.connection_state = crate::state::ClusterConnectionState::Connected {
        cluster_id: "prod".to_string(),
        display_name: "prod".to_string(),
        k8s_version: Some("v1.30.0".to_string()),
    };

    let mut sidebar = crate::navigation::SidebarLayoutState::default();
    let mut resources = crate::state::WorkspaceResourcesState::default();
    let mut tabs = crate::state::WorkspaceTabsState::new();
    tabs.activate_cluster("prod");
    let edit_tab = crate::navigation::WorkspaceTab::Edit(crate::navigation::EditTabTarget::new_edit(
        "ConfigMap",
        Some("default".to_string()),
        "app-cfg",
    ));
    tabs.open_tab(edit_tab.clone());

    let event = crate::state::ClusterBridgeEvent::KubeconfigLiveSynced {
        clusters: vec![live_sync_cluster_info("prod"), live_sync_cluster_info("stage")],
        active_context_name: Some("prod".to_string()),
        active_refresh: Some(orbit_core::kubernetes::manager::ClusterSwitchOutcome {
            context_name: "prod".to_string(),
            healthy: true,
            k8s_version: Some("v1.31.0".to_string()),
            error_message: None,
        }),
        refresh_error: None,
        profile: Some(live_sync_profile("prod")),
        active_context_removed: false,
        clear_kubeconfig_error: true,
        refreshed_background_clusters: Vec::new(),
        removed_background_clusters: Vec::new(),
    };

    let notif = crate::shell::coordinator::live_sync_active_feedback(Some("prod"), &event)
        .expect("expected info notification");
    assert_eq!(notif.0, crate::components::NotificationSeverity::Info);
    assert_eq!(notif.1, "Credentials Refreshed");
    assert!(
        crate::shell::coordinator::live_sync_active_feedback(Some("other"), &event).is_none(),
        "stale active context must not emit notification"
    );

    let cmds = crate::shell::coordinator::apply_cluster_event_with_tabs(
        &mut state,
        &mut sidebar,
        &mut resources,
        &mut tabs,
        event,
    );
    assert_eq!(state.clusters.len(), 2);
    assert!(tabs.open_tabs().contains(&edit_tab));
    assert!(cmds.iter().any(|c| matches!(
        c,
        crate::state::ClusterBridgeCommand::SyncActiveWatchers { .. }
    )));
}

#[test]
fn test_live_sync_unhealthy_refresh_transitions_to_unreachable_with_warning_notification() {
    let mut state = crate::state::ClusterSwitcherState::default();
    state.clusters = vec![live_sync_cluster_info("prod")];
    state.active_cluster_id = Some("prod".to_string());
    state.connection_state = crate::state::ClusterConnectionState::Connected {
        cluster_id: "prod".to_string(),
        display_name: "prod".to_string(),
        k8s_version: Some("v1.31.0".to_string()),
    };

    let event = crate::state::ClusterBridgeEvent::KubeconfigLiveSynced {
        clusters: vec![live_sync_cluster_info("prod")],
        active_context_name: Some("prod".to_string()),
        active_refresh: Some(orbit_core::kubernetes::manager::ClusterSwitchOutcome {
            context_name: "prod".to_string(),
            healthy: false,
            k8s_version: None,
            error_message: Some("401 Unauthorized".to_string()),
        }),
        refresh_error: None,
        profile: Some(live_sync_profile("prod")),
        active_context_removed: false,
        clear_kubeconfig_error: true,
        refreshed_background_clusters: Vec::new(),
        removed_background_clusters: Vec::new(),
    };

    let notif = crate::shell::coordinator::live_sync_active_feedback(Some("prod"), &event)
        .expect("expected warning notification");
    assert_eq!(notif.0, crate::components::NotificationSeverity::Warning);
    assert_eq!(notif.1, "Cluster Auth/Endpoint Error");

    state.apply_event(event);
    assert!(matches!(
        state.connection_state,
        crate::state::ClusterConnectionState::Unreachable { .. }
    ));
}

#[test]
fn test_live_sync_stale_active_context_does_not_overwrite_newer_cluster() {
    let mut state = crate::state::ClusterSwitcherState::default();
    state.clusters = vec![live_sync_cluster_info("ctx-b")];
    state.active_cluster_id = Some("ctx-b".to_string());
    state.active_profile = Some(live_sync_profile("ctx-b"));
    state.connection_state = crate::state::ClusterConnectionState::Connected {
        cluster_id: "ctx-b".to_string(),
        display_name: "ctx-b".to_string(),
        k8s_version: Some("v1.31.0".to_string()),
    };

    let stale_event = crate::state::ClusterBridgeEvent::KubeconfigLiveSynced {
        clusters: vec![live_sync_cluster_info("ctx-a"), live_sync_cluster_info("ctx-b")],
        active_context_name: Some("ctx-a".to_string()),
        active_refresh: Some(orbit_core::kubernetes::manager::ClusterSwitchOutcome {
            context_name: "ctx-a".to_string(),
            healthy: false,
            k8s_version: None,
            error_message: Some("stale auth failure".to_string()),
        }),
        refresh_error: None,
        profile: Some(live_sync_profile("ctx-a")),
        active_context_removed: false,
        clear_kubeconfig_error: true,
        refreshed_background_clusters: Vec::new(),
        removed_background_clusters: Vec::new(),
    };

    state.apply_event(stale_event);
    assert_eq!(state.clusters.len(), 2);
    assert_eq!(state.active_cluster_id.as_deref(), Some("ctx-b"));
    assert_eq!(
        state.active_profile.as_ref().and_then(|p| p.active_context.as_deref()),
        Some("ctx-b")
    );
    assert!(matches!(
        state.connection_state,
        crate::state::ClusterConnectionState::Connected { .. }
    ));
}

#[test]
fn test_live_sync_active_context_removed_keeps_session_and_produces_warning() {
    let mut state = crate::state::ClusterSwitcherState::default();
    state.clusters = vec![live_sync_cluster_info("prod"), live_sync_cluster_info("stage")];
    state.active_cluster_id = Some("prod".to_string());
    state.connection_state = crate::state::ClusterConnectionState::Connected {
        cluster_id: "prod".to_string(),
        display_name: "prod".to_string(),
        k8s_version: Some("v1.31.0".to_string()),
    };

    let event = crate::state::ClusterBridgeEvent::KubeconfigLiveSynced {
        clusters: vec![live_sync_cluster_info("stage")],
        active_context_name: Some("prod".to_string()),
        active_refresh: None,
        refresh_error: None,
        profile: Some(live_sync_profile("prod")),
        active_context_removed: true,
        clear_kubeconfig_error: true,
        refreshed_background_clusters: Vec::new(),
    removed_background_clusters: Vec::new(),
};

    let notif = crate::shell::coordinator::live_sync_active_feedback(Some("prod"), &event)
        .expect("expected warning notification");
    assert_eq!(notif.0, crate::components::NotificationSeverity::Warning);
    assert_eq!(notif.1, "Active Context Removed");

    state.apply_event(event);
    assert_eq!(state.clusters.len(), 1);
    assert_eq!(state.active_cluster_id.as_deref(), Some("prod"));
    assert!(matches!(
        state.connection_state,
        crate::state::ClusterConnectionState::Connected { .. }
    ));
}
