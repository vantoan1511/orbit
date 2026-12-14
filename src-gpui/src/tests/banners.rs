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
    assert_eq!(fresh.disconnected_tab(), DisconnectedWelcomeTab::Clusters);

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
    assert_eq!(
        already_dismissed.disconnected_tab(),
        DisconnectedWelcomeTab::Clusters
    );
}

#[test]
fn test_migration_welcome_state_opens_for_upgraded_user_and_dismisses_idempotently() {
    let config = orbit_core::config::OrbitConfig::default();
    let mut state =
        MigrationWelcomeState::from_startup(Some(sample_migration_marker(true)), &config);
    assert!(state.is_open());
    assert!(!state.is_dismissed());
    assert_eq!(
        state.disconnected_tab(),
        DisconnectedWelcomeTab::MigrationWelcome
    );

    state.select_disconnected_tab(DisconnectedWelcomeTab::Clusters);
    assert_eq!(state.disconnected_tab(), DisconnectedWelcomeTab::Clusters);

    assert_eq!(
        state.dismiss(),
        Some(NATIVE_MIGRATION_WELCOME_ID.to_string())
    );
    assert!(!state.is_open());
    assert!(state.is_dismissed());
    assert_eq!(state.disconnected_tab(), DisconnectedWelcomeTab::Clusters);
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
