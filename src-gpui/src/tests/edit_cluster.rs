use orbit_core::kubernetes::kubeconfig_import::{
    ClusterConfigSource, ClusterEditDetails, ManualAuthType, UpdateClusterOutcome,
};
use orbit_core::kubernetes::models::ClusterInfo;

use crate::shell::coordinator::apply_edit_cluster_modal_event;
use crate::state::{
    ClusterBridgeEvent, EditClusterFieldId, EditClusterKeyResult, EditClusterModalState,
};

fn sample_cluster(id: &str) -> ClusterInfo {
    ClusterInfo {
        id: id.to_string(),
        name: id.to_string(),
        status: "healthy".to_string(),
        alias: Some("Prod Primary".to_string()),
        tags: vec!["prod".to_string()],
        color: Some("#3b82f6".to_string()),
        description: Some("Main cluster".to_string()),
        server_url: Some("https://old.example.com:6443".to_string()),
        safe_mode: true,
    }
}

fn managed_details(id: &str) -> ClusterEditDetails {
    ClusterEditDetails {
        cluster_id: id.to_string(),
        source: ClusterConfigSource::OrbitManaged {
            file_path: "/tmp/orbit.yaml".to_string(),
        },
        server_url: Some("https://managed.example.com:6443".to_string()),
        auth_type_label: "Token".to_string(),
        editable_auth_type: Some(ManualAuthType::Token),
        username: None,
        insecure_skip_tls_verify: false,
        has_token: true,
        has_client_cert: false,
        has_client_key: false,
        has_password: false,
        has_ca_cert: true,
    }
}

#[test]
fn test_edit_cluster_state_open_initializes_metadata_and_applies_loaded_details() {
    let mut state = EditClusterModalState::default();
    state.open(&sample_cluster("prod-ctx"), true);

    assert!(state.is_open);
    assert!(state.is_loading_details);
    assert!(state.is_active);
    assert_eq!(state.alias, "Prod Primary");
    assert_eq!(state.description, "Main cluster");
    assert_eq!(state.color.as_deref(), Some("#3b82f6"));
    assert_eq!(state.tags, vec!["prod".to_string()]);
    assert!(state.safe_mode);

    assert!(state.apply_details(&managed_details("prod-ctx")));
    assert!(!state.is_loading_details);
    assert!(state.is_orbit_managed());
    assert_eq!(state.server_url, "https://managed.example.com:6443");
    assert_eq!(state.auth_type, Some(ManualAuthType::Token));
    assert!(state.has_token);
    assert!(state.has_ca_cert);
    assert!(!state.has_connection_changes());
}

#[test]
fn test_edit_cluster_state_ignores_stale_events_for_other_cluster_id() {
    let mut state = EditClusterModalState::default();
    state.open(&sample_cluster("prod-ctx"), false);

    assert!(!apply_edit_cluster_modal_event(
        &mut state,
        &ClusterBridgeEvent::ClusterEditDetailsLoaded {
            details: managed_details("other-ctx"),
        },
    ));
    assert!(state.is_loading_details);

    assert!(!apply_edit_cluster_modal_event(
        &mut state,
        &ClusterBridgeEvent::ClusterUpdated(UpdateClusterOutcome {
            cluster_id: "other-ctx".to_string(),
            clusters: Vec::new(),
            reconnected: false,
            switch_outcome: None,
            profile: None,
        }),
    ));
    assert!(state.is_open);

    state.is_submitting = true;
    assert!(!apply_edit_cluster_modal_event(
        &mut state,
        &ClusterBridgeEvent::ClusterUpdateFailed {
            cluster_id: "other-ctx".to_string(),
            message: "stale error".to_string(),
        },
    ));
    assert!(state.is_submitting);
    assert!(state.submit_error.is_none());

    // Matching failure updates modal
    assert!(apply_edit_cluster_modal_event(
        &mut state,
        &ClusterBridgeEvent::ClusterUpdateFailed {
            cluster_id: "prod-ctx".to_string(),
            message: "real error".to_string(),
        },
    ));
    assert!(!state.is_submitting);
    assert_eq!(state.submit_error.as_deref(), Some("real error"));
}

#[test]
fn test_edit_cluster_state_build_request_omits_connection_patch_for_external_and_when_unchanged() {
    // External cluster never emits connection_patch
    let mut ext = EditClusterModalState::default();
    ext.open(&sample_cluster("ext-ctx"), false);
    ext.apply_details(&ClusterEditDetails {
        source: ClusterConfigSource::External {
            file_path: Some("/home/user/.kube/config".to_string()),
        },
        ..managed_details("ext-ctx")
    });
    ext.set_field_text(EditClusterFieldId::Alias, "Renamed Ext".to_string());
    let req = ext.build_request().expect("external request should build");
    assert_eq!(req.customization.alias.as_deref(), Some("Renamed Ext"));
    assert!(req.connection_patch.is_none());

    // Managed cluster without connection changes omits patch
    let mut managed = EditClusterModalState::default();
    managed.open(&sample_cluster("m-ctx"), true);
    managed.apply_details(&managed_details("m-ctx"));
    let req_unchanged = managed.build_request().expect("unchanged request");
    assert!(req_unchanged.connection_patch.is_none());
    assert!(!managed.will_reconnect_on_save());

    // Switching auth type without required credentials fails validation
    managed.auth_type = Some(ManualAuthType::Basic);
    assert!(managed.has_connection_changes());
    assert!(managed.will_reconnect_on_save());
    assert!(managed.build_request().is_err());

    managed.set_field_text(EditClusterFieldId::Username, "admin".to_string());
    managed.set_field_text(EditClusterFieldId::Password, "secret".to_string());
    let req_changed = managed.build_request().expect("basic switch request");
    let patch = req_changed.connection_patch.expect("patch should exist");
    assert_eq!(patch.auth_type, Some(ManualAuthType::Basic));
    assert_eq!(patch.username.as_deref(), Some("admin"));
    assert_eq!(patch.password.as_deref(), Some("secret"));
}

#[test]
fn test_edit_cluster_state_tags_and_keyboard_navigation() {
    let mut state = EditClusterModalState::default();
    state.open(&sample_cluster("prod-ctx"), false);

    state.set_field_text(EditClusterFieldId::TagInput, "eu-west".to_string());
    state.commit_tag_input();
    assert_eq!(state.tags, vec!["prod".to_string(), "eu-west".to_string()]);
    assert!(state.tag_input.is_empty());

    // Duplicate ignored
    state.add_tag("eu-west");
    assert_eq!(state.tags.len(), 2);

    state.remove_tag("prod");
    assert_eq!(state.tags, vec!["eu-west".to_string()]);

    assert_eq!(
        state.handle_key_input("escape"),
        EditClusterKeyResult::CloseModal
    );
    state.is_submitting = true;
    assert_eq!(
        state.handle_key_input("escape"),
        EditClusterKeyResult::Consumed
    );
    state.is_submitting = false;
    state.focused_field = None;
    assert_eq!(
        state.handle_key_input("enter"),
        EditClusterKeyResult::Submit
    );
}

#[test]
fn test_cluster_updated_event_flows_through_coordinator_and_reconnects_watchers() {
    let mut state = crate::state::ClusterSwitcherState::default();
    let mut sidebar = crate::navigation::SidebarLayoutState::default();
    let mut resources = crate::state::WorkspaceResourcesState::default();
    let mut tabs = crate::state::WorkspaceTabsState::default();

    let updated = ClusterInfo {
        id: "prod-ctx".to_string(),
        name: "prod-ctx".to_string(),
        status: "healthy".to_string(),
        alias: Some("Prod Renamed".to_string()),
        tags: vec!["tier-1".to_string()],
        color: Some("#10b981".to_string()),
        description: None,
        server_url: Some("https://new.example.com:6443".to_string()),
        safe_mode: true,
    };

    // Metadata-only update updates clusters without emitting reconnect commands
    let meta_cmds = crate::shell::coordinator::apply_cluster_event_with_tabs(
        &mut state,
        &mut sidebar,
        &mut resources,
        &mut tabs,
        ClusterBridgeEvent::ClusterUpdated(UpdateClusterOutcome {
            cluster_id: "prod-ctx".to_string(),
            clusters: vec![updated.clone()],
            reconnected: false,
            switch_outcome: None,
            profile: None,
        }),
    );
    assert!(meta_cmds.is_empty());
    assert_eq!(state.clusters.len(), 1);
    assert_eq!(state.clusters[0].alias.as_deref(), Some("Prod Renamed"));

    // Active cluster reconnect restarts watchers and updates connection state
    let reconnect_cmds = crate::shell::coordinator::apply_cluster_event_with_tabs(
        &mut state,
        &mut sidebar,
        &mut resources,
        &mut tabs,
        ClusterBridgeEvent::ClusterUpdated(UpdateClusterOutcome {
            cluster_id: "prod-ctx".to_string(),
            clusters: vec![updated],
            reconnected: true,
            switch_outcome: Some(orbit_core::kubernetes::manager::ClusterSwitchOutcome {
                context_name: "prod-ctx".to_string(),
                healthy: true,
                k8s_version: Some("v1.31.0".to_string()),
                error_message: None,
            }),
            profile: None,
        }),
    );
    assert!(
        !reconnect_cmds.is_empty(),
        "reconnected ClusterUpdated must restart watchers/loads"
    );
    assert!(matches!(
        state.connection_state,
        crate::state::ClusterConnectionState::Connected { ref cluster_id, .. }
            if cluster_id == "prod-ctx"
    ));
}
