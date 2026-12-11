use gpui::component::alert::AlertVariant;
use orbit_core::releases::ReleaseUpdateInfo;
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

#[test]
fn test_persisted_dismissal_hides_banner_and_returns_id_for_storage() {
    let mut state = WorkspaceBannerState::default();
    let release = ReleaseUpdateInfo {
        version: "0.21.0".to_string(),
        tag_name: "v0.21.0".to_string(),
        html_url: "https://github.com/vantoan1511/orbit/releases/tag/v0.21.0".to_string(),
        title: Some("Orbit v0.21.0".to_string()),
    };
    let banner = app_update_banner(&release);
    let banner_id = banner.id.clone();
    state.upsert(banner);
    assert_eq!(state.visible_banners().len(), 1);

    let persist_id = state.dismiss(&banner_id);
    assert_eq!(persist_id, Some(banner_id.clone()));
    assert!(state.is_dismissed(&banner_id));
    assert!(state.visible_banners().is_empty());
}

#[test]
fn test_hydrated_persisted_dismissals_suppress_reupserted_update_banner() {
    let mut state = WorkspaceBannerState::from_persisted(["app-update-v0.21.0".to_string()]);
    let release = ReleaseUpdateInfo {
        version: "0.21.0".to_string(),
        tag_name: "v0.21.0".to_string(),
        html_url: "https://github.com/vantoan1511/orbit/releases/tag/v0.21.0".to_string(),
        title: None,
    };
    state.upsert(app_update_banner(&release));

    assert!(state.is_dismissed("app-update-v0.21.0"));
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
            action: None,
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
        action: None,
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
fn app_update_ready_banner_has_restart_action() {
    let banner = app_update_ready_banner(&staged_update("0.21.0"));
    assert_eq!(banner.id, "app-update-ready-v0.21.0");
    assert!(banner.message.contains("0.21.0"));
    assert_eq!(banner.action, Some(WorkspaceBannerAction::RestartToUpdate));
    assert_eq!(banner.persistence, BannerPersistence::SessionOnly);
    assert!(banner.closable);
}

#[test]
fn ready_banner_replaces_available_banner() {
    let mut state = WorkspaceBannerState::default();
    let release = ReleaseUpdateInfo {
        version: "0.21.0".to_string(),
        tag_name: "v0.21.0".to_string(),
        html_url: "https://github.com/vantoan1511/orbit/releases/tag/v0.21.0".to_string(),
        title: None,
    };
    state.upsert(app_update_banner(&release));
    state.apply_update_ready(&staged_update("0.21.0"));

    let visible = state.visible_banners();
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].id, "app-update-ready-v0.21.0");
}

#[test]
fn restart_action_ignored_while_applying_or_when_nothing_staged() {
    let mut update = AppUpdateState::default();
    assert!(update.begin_apply().is_none());

    let release = ReleaseUpdateInfo {
        version: "0.21.0".to_string(),
        tag_name: "v0.21.0".to_string(),
        html_url: "https://github.com/vantoan1511/orbit/releases/tag/v0.21.0".to_string(),
        title: None,
    };
    update.set_available(release.clone());
    update.set_staged(staged_update("0.21.0"));
    assert!(!update.is_applying());
    assert!(update.begin_apply().is_some());
    assert!(update.is_applying());
    assert!(update.begin_apply().is_none());

    assert_eq!(update.apply_failed(false), Some(release));
    assert!(!update.is_applying());
    assert!(update.begin_apply().is_some());

    // Post-swap relaunch failure consumes staged artifact so retry cannot run on a moved file.
    assert_eq!(update.apply_failed(true), None);
    assert!(!update.is_applying());
    assert!(update.begin_apply().is_none());
}

#[test]
fn available_banner_ignored_once_ready_banner_is_present() {
    let mut state = WorkspaceBannerState::default();
    let release = ReleaseUpdateInfo {
        version: "0.21.0".to_string(),
        tag_name: "v0.21.0".to_string(),
        html_url: "https://github.com/vantoan1511/orbit/releases/tag/v0.21.0".to_string(),
        title: None,
    };
    state.apply_update_ready(&staged_update("0.21.0"));
    state.apply_update_available(&release);

    let visible = state.visible_banners();
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].id, "app-update-ready-v0.21.0");
}

#[test]
fn apply_update_failed_restores_available_or_clears_ready_banner() {
    let mut state = WorkspaceBannerState::default();
    let release = ReleaseUpdateInfo {
        version: "0.21.0".to_string(),
        tag_name: "v0.21.0".to_string(),
        html_url: "https://github.com/vantoan1511/orbit/releases/tag/v0.21.0".to_string(),
        title: None,
    };
    state.apply_update_ready(&staged_update("0.21.0"));
    state.apply_update_failed(Some(&release));

    let visible = state.visible_banners();
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].id, "app-update-v0.21.0");

    state.apply_update_ready(&staged_update("0.21.0"));
    state.apply_update_failed(None);
    assert!(state.visible_banners().is_empty());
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
