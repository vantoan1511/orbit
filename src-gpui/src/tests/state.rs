use super::*;
use crate::navigation::{EditTabTarget, LogsTabTarget, WorkspaceTab, WorkspaceView};
use orbit_core::config::OrbitConfig;
use orbit_core::kubernetes::manager::ClusterSwitchOutcome;
use orbit_core::kubernetes::models::{
    ClusterInfo, ConfigMapInfo, CronJobInfo, DaemonSetInfo, DeploymentInfo, EventInfo, HpaInfo,
    IngressInfo, JobInfo, NamespaceInfo, NodeInfo, PersistentVolumeClaimInfo, PersistentVolumeInfo,
    PodInfo, PodMetricItem, PolicyInfo, ReplicaSetInfo, SecretInfo, ServiceInfo, StatefulSetInfo,
    StorageClassInfo, UserProfileInfo,
};
use orbit_core::kubernetes::overview::ClusterOverviewSummary;
use orbit_core::kubernetes::port_forward::PersistedPortForward;
use orbit_core::kubernetes::services::ServiceEndpointsSnapshot;
use orbit_core::kubernetes::storage_overview::StorageOverviewSnapshot;
use orbit_core::kubernetes::watchers::{WatchAction, WatchUpdate};
use orbit_core::kubernetes::workloads_overview::WorkloadsOverviewSnapshot;

fn sample_cluster(id: &str, alias: Option<&str>, server_url: Option<&str>) -> ClusterInfo {
    ClusterInfo {
        id: id.to_string(),
        name: id.to_string(),
        status: "offline".to_string(),
        alias: alias.map(ToString::to_string),
        tags: Vec::new(),
        color: None,
        description: None,
        server_url: server_url.map(ToString::to_string),
        safe_mode: false,
    }
}

fn sample_profile(context: &str, server_url: Option<&str>) -> UserProfileInfo {
    UserProfileInfo {
        active_context: Some(context.to_string()),
        user_name: Some("admin".to_string()),
        auth_type: "Certificate".to_string(),
        cluster_name: Some("prod-cluster".to_string()),
        server_url: server_url.map(ToString::to_string),
        kubeconfig_paths: vec!["~/.kube/config".to_string()],
        k8s_version: Some("Connected".to_string()),
    }
}

#[test]
fn test_contexts_loaded_keeps_disconnected_state_and_captures_kubeconfig_error() {
    let mut state = ClusterSwitcherState::new();
    let clusters = vec![sample_cluster(
        "ctx-1",
        Some("Prod US"),
        Some("https://10.0.0.1:6443"),
    )];

    state.apply_event(ClusterBridgeEvent::ContextsLoaded {
        clusters: clusters.clone(),
        kubeconfig_error: Some("Failed to parse custom kubeconfig".to_string()),
    });

    assert_eq!(state.connection_state, ClusterConnectionState::Disconnected);
    assert_eq!(state.clusters, clusters);
    assert_eq!(
        state.kubeconfig_error.as_deref(),
        Some("Failed to parse custom kubeconfig")
    );
    assert!(!state.error_banner_dismissed);
}

#[test]
fn test_begin_switch_closes_dropdown_and_enters_connecting_state() {
    let mut state = ClusterSwitcherState::new();
    state.clusters = vec![sample_cluster("ctx-1", Some("Prod US"), None)];
    state.dropdown_open = true;

    let cmd = state.begin_switch("ctx-1");
    assert!(!state.dropdown_open);
    assert_eq!(
        cmd,
        Some(ClusterBridgeCommand::SwitchCluster {
            cluster_id: "ctx-1".to_string(),
            generation: 1,
        })
    );
    assert_eq!(state.switch_generation, 1);
    assert_eq!(
        state.connection_state,
        ClusterConnectionState::Connecting {
            cluster_id: "ctx-1".to_string(),
            display_name: "Prod US".to_string(),
        }
    );

    // Duplicate switch to same already-connecting context is ignored and does not bump generation
    assert_eq!(state.begin_switch("ctx-1"), None);
    assert_eq!(state.switch_generation, 1);
}

#[test]
fn test_apply_event_connected_updates_active_cluster_and_profile() {
    let mut state = ClusterSwitcherState::new();
    state.error_banner_dismissed = true;
    let clusters = vec![sample_cluster(
        "ctx-1",
        Some("Prod US"),
        Some("https://10.0.0.1:6443"),
    )];
    let profile = sample_profile("ctx-1", Some("https://10.0.0.1:6443"));

    assert!(state.apply_event(ClusterBridgeEvent::ClusterConnected {
        generation: 0,
        outcome: ClusterSwitchOutcome {
            context_name: "ctx-1".to_string(),
            healthy: true,
            k8s_version: Some("v1.31.2".to_string()),
            error_message: None,
        },
        clusters,
        profile: profile.clone(),
        reused_connection: false,
        evicted_cluster_id: None,
    }));

    assert_eq!(state.active_cluster_id.as_deref(), Some("ctx-1"));
    assert!(!state.error_banner_dismissed);
    assert_eq!(
        state
            .active_profile
            .as_ref()
            .and_then(|p| p.user_name.as_deref()),
        Some("admin")
    );
    assert_eq!(
        state.connection_state,
        ClusterConnectionState::Connected {
            cluster_id: "ctx-1".to_string(),
            display_name: "Prod US".to_string(),
            k8s_version: Some("v1.31.2".to_string()),
        }
    );
    assert_eq!(state.active_cluster().map(|c| c.id.as_str()), Some("ctx-1"));
}

#[test]
fn test_apply_event_unreachable_and_connection_error_surface_diagnostics() {
    let mut state = ClusterSwitcherState::new();
    let clusters = vec![sample_cluster("ctx-down", None, Some("http://127.0.0.1:1"))];
    let profile = sample_profile("ctx-down", Some("http://127.0.0.1:1"));

    assert!(state.apply_event(ClusterBridgeEvent::ClusterUnreachable {
        generation: 0,
        outcome: ClusterSwitchOutcome {
            context_name: "ctx-down".to_string(),
            healthy: false,
            k8s_version: None,
            error_message: Some("connection refused".to_string()),
        },
        clusters: clusters.clone(),
        profile,
    }));

    assert_eq!(
        state.connection_state,
        ClusterConnectionState::Unreachable {
            cluster_id: "ctx-down".to_string(),
            display_name: "ctx-down".to_string(),
            server_url: Some("http://127.0.0.1:1".to_string()),
            error_message: "connection refused".to_string(),
        }
    );

    let reconnect_cmd = state.begin_reconnect();
    assert_eq!(
        reconnect_cmd,
        Some(ClusterBridgeCommand::ReconnectActiveCluster { generation: 1 })
    );

    assert!(state.apply_event(ClusterBridgeEvent::ConnectionError {
        generation: 1,
        cluster_id: Some("ctx-down".to_string()),
        message: "Invalid client certificate".to_string(),
        clusters,
    }));

    assert!(!state.error_banner_dismissed);
    assert_eq!(
        state.connection_state,
        ClusterConnectionState::Error {
            cluster_id: Some("ctx-down".to_string()),
            display_name: Some("ctx-down".to_string()),
            error_message: "Invalid client certificate".to_string(),
        }
    );
}

#[test]
fn test_cluster_display_name_prefers_non_empty_alias() {
    let mut state = ClusterSwitcherState::new();
    state.clusters = vec![
        sample_cluster("prod-ctx", Some("Prod US"), None),
        sample_cluster("dev-ctx", Some("   "), None),
        sample_cluster("staging-ctx", None, None),
    ];

    assert_eq!(state.cluster_display_name("prod-ctx"), "Prod US");
    assert_eq!(state.cluster_display_name("dev-ctx"), "dev-ctx");
    assert_eq!(state.cluster_display_name("staging-ctx"), "staging-ctx");
    assert_eq!(state.cluster_display_name("unknown-ctx"), "unknown-ctx");
}

#[test]
fn test_cluster_switcher_begin_disconnect_clears_active_state_and_is_idempotent() {
    let mut state = ClusterSwitcherState::new();
    assert_eq!(state.begin_disconnect(), None);

    let clusters = vec![sample_cluster(
        "ctx-1",
        Some("Prod"),
        Some("https://10.0.0.1"),
    )];
    let profile = sample_profile("ctx-1", Some("https://10.0.0.1"));
    assert!(state.apply_event(ClusterBridgeEvent::ClusterConnected {
        generation: 0,
        outcome: ClusterSwitchOutcome {
            context_name: "ctx-1".to_string(),
            healthy: true,
            k8s_version: Some("v1.31.2".to_string()),
            error_message: None,
        },
        clusters: clusters.clone(),
        profile: profile.clone(),
        reused_connection: false,
        evicted_cluster_id: None,
    }));
    state.dropdown_open = true;
    state.error_banner_dismissed = true;

    assert_eq!(
        state.begin_disconnect(),
        Some(ClusterBridgeCommand::DisconnectCluster {
            cluster_id: Some("ctx-1".to_string()),
            generation: 1,
        })
    );
    assert!(state.active_cluster_id.is_none());
    assert!(state.active_profile.is_none());
    assert!(!state.dropdown_open);
    assert!(!state.error_banner_dismissed);
    assert_eq!(state.connection_state, ClusterConnectionState::Disconnected);
    assert_eq!(state.begin_disconnect(), None);
    assert_eq!(state.switch_generation, 1);

    // Connecting, Unreachable, and Error states with a cluster_id can also disconnect
    state.connection_state = ClusterConnectionState::Connecting {
        cluster_id: "ctx-1".to_string(),
        display_name: "Prod".to_string(),
    };
    assert_eq!(
        state.begin_disconnect(),
        Some(ClusterBridgeCommand::DisconnectCluster {
            cluster_id: Some("ctx-1".to_string()),
            generation: 2,
        })
    );

    assert!(state.apply_event(ClusterBridgeEvent::ClusterUnreachable {
        generation: 2,
        outcome: ClusterSwitchOutcome {
            context_name: "ctx-1".to_string(),
            healthy: false,
            k8s_version: None,
            error_message: Some("timeout".to_string()),
        },
        clusters: clusters.clone(),
        profile,
    }));
    assert_eq!(
        state.begin_disconnect(),
        Some(ClusterBridgeCommand::DisconnectCluster {
            cluster_id: Some("ctx-1".to_string()),
            generation: 3,
        })
    );

    assert!(state.apply_event(ClusterBridgeEvent::ConnectionError {
        generation: 3,
        cluster_id: Some("ctx-1".to_string()),
        message: "bad cert".to_string(),
        clusters,
    }));
    assert_eq!(
        state.begin_disconnect(),
        Some(ClusterBridgeCommand::DisconnectCluster {
            cluster_id: Some("ctx-1".to_string()),
            generation: 4,
        })
    );
}

#[test]
fn test_cluster_switcher_applies_cluster_disconnected_and_allows_reconnect() {
    let mut state = ClusterSwitcherState::new();
    let clusters = vec![sample_cluster(
        "ctx-1",
        Some("Prod"),
        Some("https://10.0.0.1"),
    )];
    let profile = sample_profile("ctx-1", Some("https://10.0.0.1"));

    assert!(state.apply_event(ClusterBridgeEvent::ClusterConnected {
        generation: 0,
        outcome: ClusterSwitchOutcome {
            context_name: "ctx-1".to_string(),
            healthy: true,
            k8s_version: Some("v1.31.2".to_string()),
            error_message: None,
        },
        clusters: clusters.clone(),
        profile,
        reused_connection: false,
        evicted_cluster_id: None,
    }));
    state.dropdown_open = true;

    assert!(state.apply_event(ClusterBridgeEvent::ClusterDisconnected {
        generation: 0,
        previous_cluster_id: Some("ctx-1".to_string()),
        clusters: clusters.clone(),
        next_active_cluster_id: None,
    next_active_profile: None,
}));

    assert!(state.active_cluster_id.is_none());
    assert!(state.active_profile.is_none());
    assert!(!state.dropdown_open);
    assert_eq!(state.connection_state, ClusterConnectionState::Disconnected);
    assert_eq!(state.clusters.len(), 1);

    let cmd = state.begin_switch("ctx-1");
    assert_eq!(
        cmd,
        Some(ClusterBridgeCommand::SwitchCluster {
            cluster_id: "ctx-1".to_string(),
            generation: 1,
        })
    );
}

#[test]
fn test_cluster_switcher_switch_generation_monotonic_and_ignores_stale_responses() {
    let mut state = ClusterSwitcherState::new();
    let clusters = vec![
        sample_cluster("ctx-1", Some("Cluster 1"), Some("https://10.0.0.1")),
        sample_cluster("ctx-2", Some("Cluster 2"), Some("https://10.0.0.2")),
    ];
    state.clusters = clusters.clone();

    assert_eq!(
        state.begin_switch("ctx-1"),
        Some(ClusterBridgeCommand::SwitchCluster {
            cluster_id: "ctx-1".to_string(),
            generation: 1,
        })
    );
    assert_eq!(state.begin_switch("ctx-1"), None);
    assert_eq!(state.switch_generation, 1);

    assert_eq!(
        state.begin_switch("ctx-2"),
        Some(ClusterBridgeCommand::SwitchCluster {
            cluster_id: "ctx-2".to_string(),
            generation: 2,
        })
    );

    let stale_connected = ClusterBridgeEvent::ClusterConnected {
        generation: 1,
        outcome: ClusterSwitchOutcome {
            context_name: "ctx-1".to_string(),
            healthy: true,
            k8s_version: Some("v1.30.0".to_string()),
            error_message: None,
        },
        clusters: clusters.clone(),
        profile: sample_profile("ctx-1", Some("https://10.0.0.1")),
        reused_connection: false,
        evicted_cluster_id: None,
    };
    assert!(!state.apply_event(stale_connected));
    assert_eq!(state.active_cluster_id, None);
    assert_eq!(
        state.connection_state,
        ClusterConnectionState::Connecting {
            cluster_id: "ctx-2".to_string(),
            display_name: "Cluster 2".to_string(),
        }
    );

    let fresh_connected = ClusterBridgeEvent::ClusterConnected {
        generation: 2,
        outcome: ClusterSwitchOutcome {
            context_name: "ctx-2".to_string(),
            healthy: true,
            k8s_version: Some("v1.31.2".to_string()),
            error_message: None,
        },
        clusters,
        profile: sample_profile("ctx-2", Some("https://10.0.0.2")),
        reused_connection: false,
        evicted_cluster_id: None,
    };
    assert!(state.apply_event(fresh_connected));
    assert_eq!(state.active_cluster_id.as_deref(), Some("ctx-2"));
    assert_eq!(
        state.connection_state,
        ClusterConnectionState::Connected {
            cluster_id: "ctx-2".to_string(),
            display_name: "Cluster 2".to_string(),
            k8s_version: Some("v1.31.2".to_string()),
        }
    );
}

#[test]
fn test_cluster_switcher_stale_unreachable_and_error_ignored_after_newer_switch() {
    let mut state = ClusterSwitcherState::new();
    let clusters = vec![
        sample_cluster("ctx-1", Some("Cluster 1"), Some("https://10.0.0.1")),
        sample_cluster("ctx-2", Some("Cluster 2"), Some("https://10.0.0.2")),
    ];
    state.clusters = clusters.clone();

    assert_eq!(
        state.begin_switch("ctx-1"),
        Some(ClusterBridgeCommand::SwitchCluster {
            cluster_id: "ctx-1".to_string(),
            generation: 1,
        })
    );
    assert_eq!(
        state.begin_switch("ctx-2"),
        Some(ClusterBridgeCommand::SwitchCluster {
            cluster_id: "ctx-2".to_string(),
            generation: 2,
        })
    );

    assert!(!state.apply_event(ClusterBridgeEvent::ClusterUnreachable {
        generation: 1,
        outcome: ClusterSwitchOutcome {
            context_name: "ctx-1".to_string(),
            healthy: false,
            k8s_version: None,
            error_message: Some("timed out".to_string()),
        },
        clusters: clusters.clone(),
        profile: sample_profile("ctx-1", Some("https://10.0.0.1")),
    }));
    assert!(!state.apply_event(ClusterBridgeEvent::ConnectionError {
        generation: 1,
        cluster_id: Some("ctx-1".to_string()),
        message: "auth failed".to_string(),
        clusters: clusters.clone(),
    }));
    assert_eq!(
        state.connection_state,
        ClusterConnectionState::Connecting {
            cluster_id: "ctx-2".to_string(),
            display_name: "Cluster 2".to_string(),
        }
    );

    assert!(state.apply_event(ClusterBridgeEvent::ClusterConnected {
        generation: 2,
        outcome: ClusterSwitchOutcome {
            context_name: "ctx-2".to_string(),
            healthy: true,
            k8s_version: Some("v1.31.0".to_string()),
            error_message: None,
        },
        clusters: clusters.clone(),
        profile: sample_profile("ctx-2", Some("https://10.0.0.2")),
        reused_connection: false,
        evicted_cluster_id: None,
    }));
    assert!(!state.apply_event(ClusterBridgeEvent::ClusterConnected {
        generation: 1,
        outcome: ClusterSwitchOutcome {
            context_name: "ctx-1".to_string(),
            healthy: true,
            k8s_version: Some("v1.29.0".to_string()),
            error_message: None,
        },
        clusters,
        profile: sample_profile("ctx-1", Some("https://10.0.0.1")),
        reused_connection: false,
        evicted_cluster_id: None,
    }));
    assert_eq!(state.active_cluster_id.as_deref(), Some("ctx-2"));
}

#[test]
fn test_cluster_switcher_disconnect_and_reconnect_invalidate_prior_switch_generation() {
    let mut state = ClusterSwitcherState::new();
    let clusters = vec![
        sample_cluster("ctx-1", None, Some("https://10.0.0.1")),
        sample_cluster("ctx-2", None, Some("https://10.0.0.2")),
        sample_cluster("ctx-3", None, Some("https://10.0.0.3")),
    ];
    state.clusters = clusters.clone();

    assert_eq!(
        state.begin_switch("ctx-1"),
        Some(ClusterBridgeCommand::SwitchCluster {
            cluster_id: "ctx-1".to_string(),
            generation: 1,
        })
    );
    assert_eq!(
        state.begin_disconnect(),
        Some(ClusterBridgeCommand::DisconnectCluster {
            cluster_id: Some("ctx-1".to_string()),
            generation: 2,
        })
    );
    assert!(!state.apply_event(ClusterBridgeEvent::ClusterConnected {
        generation: 1,
        outcome: ClusterSwitchOutcome {
            context_name: "ctx-1".to_string(),
            healthy: true,
            k8s_version: None,
            error_message: None,
        },
        clusters: clusters.clone(),
        profile: sample_profile("ctx-1", Some("https://10.0.0.1")),
        reused_connection: false,
        evicted_cluster_id: None,
    }));
    assert_eq!(state.connection_state, ClusterConnectionState::Disconnected);

    assert_eq!(
        state.begin_switch("ctx-2"),
        Some(ClusterBridgeCommand::SwitchCluster {
            cluster_id: "ctx-2".to_string(),
            generation: 3,
        })
    );
    assert!(!state.apply_event(ClusterBridgeEvent::ClusterDisconnected {
        generation: 2,
        previous_cluster_id: Some("ctx-1".to_string()),
        clusters: clusters.clone(),
        next_active_cluster_id: None,
    next_active_profile: None,
}));
    assert_eq!(
        state.connection_state,
        ClusterConnectionState::Connecting {
            cluster_id: "ctx-2".to_string(),
            display_name: "ctx-2".to_string(),
        }
    );

    assert!(state.apply_event(ClusterBridgeEvent::ClusterUnreachable {
        generation: 3,
        outcome: ClusterSwitchOutcome {
            context_name: "ctx-2".to_string(),
            healthy: false,
            k8s_version: None,
            error_message: Some("down".to_string()),
        },
        clusters: clusters.clone(),
        profile: sample_profile("ctx-2", Some("https://10.0.0.2")),
    }));
    assert_eq!(
        state.begin_reconnect(),
        Some(ClusterBridgeCommand::ReconnectActiveCluster { generation: 4 })
    );
    assert_eq!(
        state.begin_switch("ctx-3"),
        Some(ClusterBridgeCommand::SwitchCluster {
            cluster_id: "ctx-3".to_string(),
            generation: 5,
        })
    );
    assert!(!state.apply_event(ClusterBridgeEvent::ClusterConnected {
        generation: 4,
        outcome: ClusterSwitchOutcome {
            context_name: "ctx-2".to_string(),
            healthy: true,
            k8s_version: None,
            error_message: None,
        },
        clusters,
        profile: sample_profile("ctx-2", Some("https://10.0.0.2")),
        reused_connection: false,
        evicted_cluster_id: None,
    }));
    assert_eq!(
        state.connection_state,
        ClusterConnectionState::Connecting {
            cluster_id: "ctx-3".to_string(),
            display_name: "ctx-3".to_string(),
        }
    );
}

#[test]
fn test_cluster_switcher_cluster_added_and_updated_invalidate_stale_switch() {
    use orbit_core::kubernetes::kubeconfig_import::UpdateClusterOutcome;

    let mut state = ClusterSwitcherState::new();
    let clusters = vec![
        sample_cluster("ctx-1", None, Some("https://10.0.0.1")),
        sample_cluster("ctx-new", None, Some("https://10.0.0.2")),
        sample_cluster("ctx-upd", None, Some("https://10.0.0.3")),
    ];
    state.clusters = clusters.clone();

    assert_eq!(
        state.begin_switch("ctx-1"),
        Some(ClusterBridgeCommand::SwitchCluster {
            cluster_id: "ctx-1".to_string(),
            generation: 1,
        })
    );
    assert!(state.apply_event(ClusterBridgeEvent::ClusterAdded {
        added_contexts: vec!["ctx-new".to_string()],
        clusters: clusters.clone(),
        switch_outcome: Some(ClusterSwitchOutcome {
            context_name: "ctx-new".to_string(),
            healthy: true,
            k8s_version: Some("v1.31.0".to_string()),
            error_message: None,
        }),
        profile: Some(sample_profile("ctx-new", Some("https://10.0.0.2"))),
    }));
    assert_eq!(state.switch_generation, 2);
    assert!(!state.apply_event(ClusterBridgeEvent::ClusterConnected {
        generation: 1,
        outcome: ClusterSwitchOutcome {
            context_name: "ctx-1".to_string(),
            healthy: true,
            k8s_version: None,
            error_message: None,
        },
        clusters: clusters.clone(),
        profile: sample_profile("ctx-1", Some("https://10.0.0.1")),
        reused_connection: false,
        evicted_cluster_id: None,
    }));
    assert_eq!(state.active_cluster_id.as_deref(), Some("ctx-new"));

    assert_eq!(
        state.begin_switch("ctx-1"),
        Some(ClusterBridgeCommand::SwitchCluster {
            cluster_id: "ctx-1".to_string(),
            generation: 3,
        })
    );
    assert!(state.apply_event(ClusterBridgeEvent::ClusterUpdated(UpdateClusterOutcome {
        cluster_id: "ctx-upd".to_string(),
        clusters: clusters.clone(),
        reconnected: true,
        switch_outcome: Some(ClusterSwitchOutcome {
            context_name: "ctx-upd".to_string(),
            healthy: true,
            k8s_version: Some("v1.32.0".to_string()),
            error_message: None,
        }),
        profile: Some(sample_profile("ctx-upd", Some("https://10.0.0.3"))),
    })));
    assert_eq!(state.switch_generation, 4);
    assert!(!state.apply_event(ClusterBridgeEvent::ClusterConnected {
        generation: 3,
        outcome: ClusterSwitchOutcome {
            context_name: "ctx-1".to_string(),
            healthy: true,
            k8s_version: None,
            error_message: None,
        },
        clusters,
        profile: sample_profile("ctx-1", Some("https://10.0.0.1")),
        reused_connection: false,
        evicted_cluster_id: None,
    }));
    assert_eq!(state.active_cluster_id.as_deref(), Some("ctx-upd"));
}

#[test]
fn test_cluster_switcher_unsolicited_startup_connection_error_not_stale() {
    let mut state = ClusterSwitcherState::new();
    let event = ClusterBridgeEvent::ConnectionError {
        generation: 0,
        cluster_id: None,
        message: "runtime failed".to_string(),
        clusters: Vec::new(),
    };
    assert!(!state.is_stale_transition_event(&event));
    assert!(state.apply_event(event));
    assert_eq!(
        state.connection_state,
        ClusterConnectionState::Error {
            cluster_id: None,
            display_name: None,
            error_message: "runtime failed".to_string(),
        }
    );
}

#[test]
fn test_load_resource_events_command_and_switcher_noop() {
    let cmd = ClusterBridgeCommand::LoadResourceEvents {
        cluster_id: "ctx-1".to_string(),
        generation: 3,
        namespace: Some("default".to_string()),
        object_name: None,
    };
    assert!(!cmd.is_cluster_mutation());
    assert_eq!(cmd.mutation_cluster_id(), None);

    let mut state = ClusterSwitcherState::new();
    let before = state.connection_state.clone();
    state.apply_event(ClusterBridgeEvent::ResourceEventsLoaded {
        cluster_id: "ctx-1".to_string(),
        generation: 3,
        events: Vec::new(),
    });
    state.apply_event(ClusterBridgeEvent::ResourceEventsLoadFailed {
        cluster_id: "ctx-1".to_string(),
        generation: 3,
        message: "forbidden".to_string(),
    });
    assert_eq!(state.connection_state, before);
}

#[test]
fn test_cluster_overview_state_tracks_generation_clears_on_switch_and_ignores_stale_responses() {
    use orbit_core::kubernetes::overview::{ClusterOverallHealth, NodeHealthSummary};

    let mut overview = ClusterOverviewState::default();
    let summary_a = ClusterOverviewSummary {
        k8s_version: Some("v1.31.1".to_string()),
        overall_health: ClusterOverallHealth::Healthy,
        nodes: NodeHealthSummary {
            total: 3,
            ready: 3,
            ..Default::default()
        },
        ..Default::default()
    };
    let summary_b = ClusterOverviewSummary {
        k8s_version: Some("v1.30.2".to_string()),
        overall_health: ClusterOverallHealth::Degraded,
        nodes: NodeHealthSummary {
            total: 2,
            ready: 1,
            not_ready: 1,
            ..Default::default()
        },
        ..Default::default()
    };

    let cmd_a = overview.begin_load_for_cluster("ctx-a");
    assert_eq!(
        cmd_a,
        ClusterBridgeCommand::LoadOverview {
            cluster_id: "ctx-a".to_string(),
            generation: 1,
        }
    );
    assert_eq!(overview.status, OverviewLoadStatus::Loading);
    assert!(overview.summary.is_none());

    assert!(overview.apply_loaded("ctx-a", 1, summary_a.clone()));
    assert_eq!(overview.status, OverviewLoadStatus::Loaded);
    assert_eq!(overview.summary, Some(summary_a.clone()));

    let cmd_b = overview.begin_load_for_cluster("ctx-b");
    assert_eq!(
        cmd_b,
        ClusterBridgeCommand::LoadOverview {
            cluster_id: "ctx-b".to_string(),
            generation: 2,
        }
    );
    assert_eq!(overview.generation, 2);
    assert!(overview.summary.is_none());

    assert!(!overview.apply_loaded("ctx-a", 1, summary_a));
    assert!(overview.summary.is_none());

    assert!(overview.apply_loaded("ctx-b", 2, summary_b.clone()));
    assert_eq!(overview.summary, Some(summary_b));

    overview.reset_for_disconnected();
    assert_eq!(overview.generation, 3);
    assert!(overview.cluster_id.is_none());
    assert!(overview.summary.is_none());
    assert_eq!(overview.status, OverviewLoadStatus::Idle);
}

#[test]
fn test_overview_telemetry_generation_guard_and_reset() {
    use orbit_core::kubernetes::overview::{ClusterTelemetry, TelemetrySource};

    let mut overview = ClusterOverviewState::default();
    let _ = overview.begin_load_for_cluster("ctx-a");
    let gen_after_load = overview.telemetry_generation;
    assert_eq!(overview.telemetry_status, OverviewLoadStatus::Idle);

    let cmd = overview
        .begin_telemetry_load()
        .expect("telemetry command for connected cluster");
    assert_eq!(
        cmd,
        ClusterBridgeCommand::LoadOverviewTelemetry {
            cluster_id: "ctx-a".to_string(),
            generation: gen_after_load + 1,
        }
    );
    assert_eq!(overview.telemetry_status, OverviewLoadStatus::Loading);

    let telemetry = ClusterTelemetry {
        source: TelemetrySource::LiveMetrics,
        ..Default::default()
    };
    // Stale generation and wrong cluster must be ignored
    assert!(!overview.apply_telemetry_loaded("ctx-a", gen_after_load, telemetry.clone()));
    assert!(!overview.apply_telemetry_loaded("ctx-b", gen_after_load + 1, telemetry.clone()));
    assert!(overview.telemetry.is_none());

    assert!(overview.apply_telemetry_loaded("ctx-a", gen_after_load + 1, telemetry.clone()));
    assert_eq!(overview.telemetry_status, OverviewLoadStatus::Loaded);
    assert_eq!(overview.telemetry, Some(telemetry));

    overview.set_telemetry_metric(TopConsumerMetric::Memory);
    overview.set_telemetry_scope(TopConsumerScope::Nodes);
    assert_eq!(overview.telemetry_metric, TopConsumerMetric::Memory);
    assert_eq!(overview.telemetry_scope, TopConsumerScope::Nodes);

    let next_gen = overview.telemetry_generation;
    overview.reset_for_disconnected();
    assert_eq!(overview.telemetry_generation, next_gen + 1);
    assert_eq!(overview.telemetry_status, OverviewLoadStatus::Idle);
    assert!(overview.telemetry.is_none());
    assert!(overview.telemetry_error.is_none());
    assert!(overview.begin_telemetry_load().is_none());
}

fn sample_namespace(name: &str, is_system: bool) -> NamespaceInfo {
    NamespaceInfo {
        name: name.to_string(),
        status: "Active".to_string(),
        is_system,
        age: "1d".to_string(),
        labels: Default::default(),
        annotations: Default::default(),
        uid: format!("uid-{name}"),
        created: "2026-01-01T00:00:00Z".to_string(),
    }
}

#[test]
fn test_namespace_filter_state_tracks_generation_persists_per_cluster_and_prunes_stale_names() {
    let mut config = OrbitConfig::default();
    config.update_selected_namespaces_for_cluster_view(
        "ctx-a",
        WorkspaceView::Pods.id(),
        vec!["default".to_string(), "deleted-ns".to_string()],
    );
    config.update_selected_namespaces_for_cluster_view(
        "ctx-a",
        WorkspaceView::Deployments.id(),
        vec!["payments".to_string(), "deleted-ns".to_string()],
    );
    config.update_selected_namespaces_for_cluster_view(
        "ctx-b",
        WorkspaceView::Pods.id(),
        vec!["kube-system".to_string()],
    );

    let mut ns_state = NamespaceFilterState::from_config(&config);
    assert_eq!(
        ns_state
            .selected_by_view
            .get("ctx-a")
            .and_then(|views| views.get(WorkspaceView::Pods.id())),
        Some(&vec!["default".to_string(), "deleted-ns".to_string()])
    );
    assert_eq!(
        ns_state
            .selected_by_view
            .get("ctx-b")
            .and_then(|views| views.get(WorkspaceView::Pods.id())),
        Some(&vec!["kube-system".to_string()])
    );

    let cmd_a = ns_state.begin_load_for_cluster("ctx-a");
    assert_eq!(
        cmd_a,
        ClusterBridgeCommand::LoadNamespaces {
            cluster_id: "ctx-a".to_string(),
            generation: 1,
        }
    );
    assert_eq!(ns_state.status, NamespaceLoadStatus::Loading);

    let ns_list = vec![
        sample_namespace("default", true),
        sample_namespace("kube-system", true),
        sample_namespace("payments", false),
    ];
    let (applied, mut pruned) = ns_state.apply_loaded("ctx-a", 1, ns_list.clone());
    assert!(applied);
    pruned.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        pruned,
        vec![
            (
                WorkspaceView::Deployments.id().to_string(),
                vec!["payments".to_string()]
            ),
            (
                WorkspaceView::Pods.id().to_string(),
                vec!["default".to_string()]
            ),
        ]
    );
    assert_eq!(
        ns_state.view_filter(WorkspaceView::Pods).active_selection(),
        &["default".to_string()]
    );
    assert_eq!(
        ns_state
            .view_filter(WorkspaceView::Deployments)
            .active_selection(),
        &["payments".to_string()]
    );

    let cmd_b = ns_state.begin_load_for_cluster("ctx-b");
    assert_eq!(
        cmd_b,
        ClusterBridgeCommand::LoadNamespaces {
            cluster_id: "ctx-b".to_string(),
            generation: 2,
        }
    );
    assert_eq!(
        ns_state.apply_loaded("ctx-a", 1, ns_list),
        (false, Vec::new())
    );
    assert_eq!(
        ns_state.view_filter(WorkspaceView::Pods).active_selection(),
        &["kube-system".to_string()]
    );
    assert_eq!(
        ns_state
            .selected_by_view
            .get("ctx-a")
            .and_then(|views| views.get(WorkspaceView::Pods.id())),
        Some(&vec!["default".to_string()])
    );
}

#[test]
fn test_namespace_filter_state_multi_select_search_and_resource_matching() {
    let mut ns_state = NamespaceFilterState::default();
    ns_state.begin_load_for_cluster("ctx-a");
    let ns_list = vec![
        sample_namespace("default", true),
        sample_namespace("kube-system", true),
        sample_namespace("monitoring", true),
        sample_namespace("payments", false),
    ];
    ns_state.apply_loaded("ctx-a", 1, ns_list);

    let initial_pods_rev = ns_state.selection_revision_for_view(WorkspaceView::Pods);
    let initial_deployments_rev = ns_state.selection_revision_for_view(WorkspaceView::Deployments);

    let pods_filter = ns_state.view_filter(WorkspaceView::Pods);
    assert!(pods_filter.is_all_namespaces());
    assert_eq!(pods_filter.summary_label(), "All Namespaces");
    assert!(pods_filter.matches_resource_namespace(Some("payments")));
    assert!(pods_filter.matches_resource_namespace(None));

    // Mutating Pods does not affect Deployments or its revision
    assert_eq!(
        ns_state.toggle_namespace_for_view(WorkspaceView::Pods, "payments"),
        Some(vec!["payments".to_string()])
    );
    assert_ne!(
        ns_state.selection_revision_for_view(WorkspaceView::Pods),
        initial_pods_rev
    );
    assert_eq!(
        ns_state.selection_revision_for_view(WorkspaceView::Deployments),
        initial_deployments_rev
    );
    assert!(
        ns_state
            .view_filter(WorkspaceView::Deployments)
            .is_all_namespaces()
    );

    let pods_filter = ns_state.view_filter(WorkspaceView::Pods);
    assert_eq!(pods_filter.summary_label(), "payments");
    assert!(pods_filter.matches_resource_namespace(Some("payments")));
    assert!(!pods_filter.matches_resource_namespace(Some("default")));
    assert!(!pods_filter.matches_resource_namespace(None));

    assert_eq!(
        ns_state.toggle_namespace_for_view(WorkspaceView::Pods, "default"),
        Some(vec!["payments".to_string(), "default".to_string()])
    );
    assert_eq!(
        ns_state.view_filter(WorkspaceView::Pods).summary_label(),
        "payments +1"
    );

    assert_eq!(
        ns_state.set_single_namespace_for_view(WorkspaceView::Deployments, "monitoring"),
        Some(vec!["monitoring".to_string()])
    );
    assert_eq!(
        ns_state
            .view_filter(WorkspaceView::Deployments)
            .active_selection(),
        &["monitoring".to_string()]
    );

    // Non-namespaced views ignore mutations and always return empty filter
    assert_eq!(
        ns_state.toggle_namespace_for_view(WorkspaceView::Nodes, "default"),
        None
    );
    assert!(
        ns_state
            .view_filter(WorkspaceView::Nodes)
            .is_all_namespaces()
    );
    assert!(
        ns_state
            .view_filter(WorkspaceView::Overview)
            .is_all_namespaces()
    );
    assert_eq!(
        ns_state.selection_revision_for_view(WorkspaceView::Nodes),
        0
    );

    assert_eq!(
        ns_state.select_all_namespaces_for_view(WorkspaceView::Pods),
        Some(Vec::new())
    );
    assert!(
        ns_state
            .view_filter(WorkspaceView::Pods)
            .is_all_namespaces()
    );
    assert_eq!(
        ns_state
            .view_filter(WorkspaceView::Deployments)
            .active_selection(),
        &["monitoring".to_string()]
    );

    assert!(ns_state.handle_search_key("view:pods", "p", Some("P")));
    assert!(ns_state.handle_search_key("view:pods", "a", Some("a")));
    assert!(ns_state.handle_search_key("view:pods", "y", Some("y")));
    assert!(ns_state.handle_search_key("view:pods", "z", Some("z")));
    assert!(ns_state.handle_search_key("view:pods", "backspace", None));
    assert_eq!(ns_state.search_query_for("view:pods"), "Pay");

    let filtered: Vec<&str> = ns_state
        .filtered_namespaces_for("view:pods")
        .into_iter()
        .map(|ns| ns.name.as_str())
        .collect();
    assert_eq!(filtered, vec!["payments"]);

    // Disconnect invalidates revisions while preserving persisted selections
    let rev_before_disconnect = ns_state.selection_revision_for_view(WorkspaceView::Deployments);
    ns_state.reset_for_disconnected();
    assert_ne!(
        ns_state.selection_revision_for_view(WorkspaceView::Deployments),
        rev_before_disconnect
    );
    assert!(ns_state.selected_by_view.contains_key("ctx-a"));
}

#[test]
fn test_namespace_filter_state_tracks_independent_open_dropdowns_and_queries_per_tab() {
    let mut ns_state = NamespaceFilterState::default();
    ns_state.begin_load_for_cluster("ctx-a");
    ns_state.apply_loaded(
        "ctx-a",
        1,
        vec![
            sample_namespace("default", true),
            sample_namespace("prod-api", true),
            sample_namespace("kube-system", true),
        ],
    );

    assert!(!ns_state.is_dropdown_open());
    ns_state.open_dropdown_for("view:pods");
    ns_state.open_dropdown_for("view:deployments");

    assert!(ns_state.is_dropdown_open());
    assert!(ns_state.is_dropdown_open_for("view:pods"));
    assert!(ns_state.is_dropdown_open_for("view:deployments"));
    assert!(!ns_state.is_dropdown_open_for("view:services"));

    ns_state.set_search_query_for("view:pods", "prod".to_string());
    ns_state.set_search_query_for("view:deployments", "kube".to_string());

    let pods_filtered: Vec<&str> = ns_state
        .filtered_namespaces_for("view:pods")
        .into_iter()
        .map(|ns| ns.name.as_str())
        .collect();
    let deployments_filtered: Vec<&str> = ns_state
        .filtered_namespaces_for("view:deployments")
        .into_iter()
        .map(|ns| ns.name.as_str())
        .collect();
    assert_eq!(pods_filtered, vec!["prod-api"]);
    assert_eq!(deployments_filtered, vec!["kube-system"]);

    ns_state.close_dropdown_for("view:pods");
    assert!(!ns_state.is_dropdown_open_for("view:pods"));
    assert_eq!(ns_state.search_query_for("view:pods"), "");
    assert!(ns_state.is_dropdown_open_for("view:deployments"));
    assert_eq!(ns_state.search_query_for("view:deployments"), "kube");

    ns_state.close_all_dropdowns();
    assert!(!ns_state.is_dropdown_open());
    assert!(!ns_state.is_dropdown_open_for("view:deployments"));
    assert_eq!(ns_state.search_query_for("view:deployments"), "");
}

fn sample_deployment(name: &str, namespace: &str) -> DeploymentInfo {
    DeploymentInfo {
        kind: "Deployment".to_string(),
        name: name.to_string(),
        namespace: namespace.to_string(),
        status: "Running".to_string(),
        conditions: None,
        replicas: orbit_core::kubernetes::models::Replicas {
            current: 2,
            desired: 2,
        },
        available: 2,
        up_to_date: 2,
        age: "1h".to_string(),
        images: vec!["nginx:1.25".to_string()],
        containers: Vec::new(),
        strategy: Some("RollingUpdate".to_string()),
        min_ready_seconds: 0,
        revision_history: Some(10),
        labels: Default::default(),
        annotations: Default::default(),
        ports: vec![80],
        paused: false,
    }
}

#[test]
fn test_deployments_state_generation_guard_and_reset() {
    let mut state = DeploymentsState::default();
    assert!(state.needs_load_for_cluster("ctx-a"));

    let cmd_a = state.begin_load_for_cluster("ctx-a");
    assert_eq!(
        cmd_a,
        ClusterBridgeCommand::LoadDeployments {
            cluster_id: "ctx-a".to_string(),
            generation: 1,
        }
    );
    assert_eq!(state.status, DeploymentsLoadStatus::Loading);
    assert!(state.table.loading);
    assert!(!state.needs_load_for_cluster("ctx-a"));

    // Stale cluster or generation is ignored.
    assert!(!state.apply_loaded(
        "ctx-b",
        1,
        vec![sample_deployment("wrong-cluster", "default")],
    ));
    assert!(!state.apply_loaded("ctx-a", 99, vec![sample_deployment("wrong-gen", "default")],));
    assert!(state.deployments.is_empty());

    // Matching (cluster_id, generation) succeeds.
    assert!(state.apply_loaded("ctx-a", 1, vec![sample_deployment("api", "default")],));
    assert_eq!(state.status, DeploymentsLoadStatus::Loaded);
    assert!(!state.table.loading);
    assert_eq!(state.deployments.len(), 1);
    assert_eq!(state.deployments[0].name, "api");

    // Refresh keeps existing rows while loading.
    state.table.selected_row_key = Some("default/api".to_string());
    let refresh_cmd = state.begin_refresh().expect("refresh command");
    assert_eq!(
        refresh_cmd,
        ClusterBridgeCommand::LoadDeployments {
            cluster_id: "ctx-a".to_string(),
            generation: 2,
        }
    );
    assert_eq!(state.status, DeploymentsLoadStatus::Loading);
    assert_eq!(state.deployments.len(), 1);

    assert!(state.apply_failed("ctx-a", 2, "timeout".to_string()));
    assert_eq!(state.status, DeploymentsLoadStatus::Error);
    assert_eq!(state.error_message.as_deref(), Some("timeout"));

    // Reset for new cluster clears rows, selection, and returns to Idle.
    state.reset_for_cluster("ctx-b");
    assert_eq!(state.cluster_id.as_deref(), Some("ctx-b"));
    assert_eq!(state.status, DeploymentsLoadStatus::Idle);
    assert!(state.deployments.is_empty());
    assert!(state.error_message.is_none());
    assert!(state.table.selected_row_key.is_none());
    assert!(state.needs_load_for_cluster("ctx-b"));

    // Disconnect clears cluster_id and invalidates in-flight replies.
    let gen_before_disconnect = state.generation;
    state.reset_for_disconnected();
    assert!(state.cluster_id.is_none());
    assert_eq!(state.status, DeploymentsLoadStatus::Idle);
    assert!(state.generation > gen_before_disconnect);
}

fn sample_statefulset(name: &str, namespace: &str) -> StatefulSetInfo {
    StatefulSetInfo {
        kind: "StatefulSet".to_string(),
        name: name.to_string(),
        namespace: namespace.to_string(),
        status: "Running".to_string(),
        replicas: orbit_core::kubernetes::models::Replicas {
            current: 3,
            desired: 3,
        },
        age: "2d".to_string(),
        images: vec!["redis:7.2".to_string()],
        containers: vec![orbit_core::kubernetes::models::ContainerImageInfo {
            name: "redis".to_string(),
            image: "redis:7.2".to_string(),
        }],
        labels: Default::default(),
        annotations: Default::default(),
    }
}

#[test]
fn test_statefulsets_state_lifecycle_and_generation_guard() {
    let mut state = StatefulSetsState::default();
    assert!(state.needs_load_for_cluster("ctx-a"));

    let cmd = state.begin_load_for_cluster("ctx-a");
    assert_eq!(
        cmd,
        ClusterBridgeCommand::LoadStatefulSets {
            cluster_id: "ctx-a".to_string(),
            generation: 1,
        }
    );
    assert_eq!(state.status, StatefulSetsLoadStatus::Loading);
    assert!(state.table.loading);
    assert!(!state.needs_load_for_cluster("ctx-a"));

    // Stale cluster or generation is rejected.
    assert!(!state.apply_loaded(
        "ctx-other",
        1,
        vec![sample_statefulset("wrong-cluster", "default")],
    ));
    assert!(!state.apply_loaded(
        "ctx-a",
        99,
        vec![sample_statefulset("wrong-gen", "default")],
    ));
    assert!(state.statefulsets.is_empty());

    // Matching cluster and generation is accepted.
    assert!(state.apply_loaded("ctx-a", 1, vec![sample_statefulset("redis", "default")],));
    assert_eq!(state.status, StatefulSetsLoadStatus::Loaded);
    assert!(!state.table.loading);
    assert_eq!(state.statefulsets.len(), 1);
    assert_eq!(state.statefulsets[0].name, "redis");

    // Refresh retains cached rows while loading.
    let refresh = state.begin_refresh();
    assert_eq!(
        refresh,
        Some(ClusterBridgeCommand::LoadStatefulSets {
            cluster_id: "ctx-a".to_string(),
            generation: 2,
        })
    );
    assert_eq!(state.status, StatefulSetsLoadStatus::Loading);
    assert_eq!(state.statefulsets.len(), 1);

    assert!(state.apply_failed("ctx-a", 2, "timeout".to_string()));
    assert_eq!(state.status, StatefulSetsLoadStatus::Error);
    assert_eq!(state.error_message.as_deref(), Some("timeout"));

    // Reset for new cluster clears rows, selection, and returns to Idle.
    state.reset_for_cluster("ctx-b");
    assert_eq!(state.cluster_id.as_deref(), Some("ctx-b"));
    assert_eq!(state.status, StatefulSetsLoadStatus::Idle);
    assert!(state.statefulsets.is_empty());
    assert!(state.error_message.is_none());
    assert!(state.table.selected_row_key.is_none());
    assert!(state.needs_load_for_cluster("ctx-b"));

    // Disconnect clears cluster_id and invalidates in-flight replies.
    let gen_before_disconnect = state.generation;
    state.reset_for_disconnected();
    assert!(state.cluster_id.is_none());
    assert_eq!(state.status, StatefulSetsLoadStatus::Idle);
    assert!(state.generation > gen_before_disconnect);
}

fn sample_replicaset(name: &str, namespace: &str) -> ReplicaSetInfo {
    ReplicaSetInfo {
        kind: "ReplicaSet".to_string(),
        name: name.to_string(),
        namespace: namespace.to_string(),
        status: "Running".to_string(),
        replicas: orbit_core::kubernetes::models::Replicas {
            current: 3,
            desired: 3,
        },
        age: "2d".to_string(),
        images: vec!["nginx:1.25".to_string()],
        containers: vec![orbit_core::kubernetes::models::ContainerImageInfo {
            name: "nginx".to_string(),
            image: "nginx:1.25".to_string(),
        }],
        labels: Default::default(),
        annotations: Default::default(),
    }
}

#[test]
fn test_replicasets_state_lifecycle_and_generation_guard() {
    let mut state = ReplicaSetsState::default();
    assert!(state.needs_load_for_cluster("ctx-a"));

    let cmd = state.begin_load_for_cluster("ctx-a");
    assert_eq!(
        cmd,
        ClusterBridgeCommand::LoadReplicaSets {
            cluster_id: "ctx-a".to_string(),
            generation: 1,
        }
    );
    assert_eq!(state.status, ReplicaSetsLoadStatus::Loading);
    assert!(state.table.loading);
    assert!(!state.needs_load_for_cluster("ctx-a"));

    // Stale cluster or generation is rejected.
    assert!(!state.apply_loaded(
        "ctx-other",
        1,
        vec![sample_replicaset("wrong-cluster", "default")],
    ));
    assert!(!state.apply_loaded("ctx-a", 99, vec![sample_replicaset("wrong-gen", "default")],));
    assert!(state.replicasets.is_empty());

    // Matching cluster and generation is accepted.
    assert!(state.apply_loaded("ctx-a", 1, vec![sample_replicaset("web-rs", "default")]));
    assert_eq!(state.status, ReplicaSetsLoadStatus::Loaded);
    assert!(!state.table.loading);
    assert_eq!(state.replicasets.len(), 1);
    assert_eq!(state.replicasets[0].name, "web-rs");

    // Refresh retains cached rows while loading.
    let refresh = state.begin_refresh();
    assert_eq!(
        refresh,
        Some(ClusterBridgeCommand::LoadReplicaSets {
            cluster_id: "ctx-a".to_string(),
            generation: 2,
        })
    );
    assert_eq!(state.status, ReplicaSetsLoadStatus::Loading);
    assert_eq!(state.replicasets.len(), 1);

    assert!(state.apply_failed("ctx-a", 2, "timeout".to_string()));
    assert_eq!(state.status, ReplicaSetsLoadStatus::Error);
    assert_eq!(state.error_message.as_deref(), Some("timeout"));

    // Reset for new cluster clears rows, selection, and returns to Idle.
    state.reset_for_cluster("ctx-b");
    assert_eq!(state.cluster_id.as_deref(), Some("ctx-b"));
    assert_eq!(state.status, ReplicaSetsLoadStatus::Idle);
    assert!(state.replicasets.is_empty());
    assert!(state.error_message.is_none());
    assert!(state.table.selected_row_key.is_none());
    assert!(state.needs_load_for_cluster("ctx-b"));

    // Disconnect clears cluster_id and invalidates in-flight replies.
    let gen_before_disconnect = state.generation;
    state.reset_for_disconnected();
    assert!(state.cluster_id.is_none());
    assert_eq!(state.status, ReplicaSetsLoadStatus::Idle);
    assert!(state.generation > gen_before_disconnect);
}

fn sample_daemonset(name: &str, namespace: &str) -> DaemonSetInfo {
    DaemonSetInfo {
        kind: "DaemonSet".to_string(),
        name: name.to_string(),
        namespace: namespace.to_string(),
        status: "Running".to_string(),
        replicas: orbit_core::kubernetes::models::DaemonSetReplicas {
            desired: 3,
            current: 3,
            ready: 3,
            up_to_date: 3,
            available: 3,
        },
        age: "2d".to_string(),
        images: vec!["fluent/fluent-bit:3.0".to_string()],
        containers: vec![orbit_core::kubernetes::models::ContainerImageInfo {
            name: "fluent-bit".to_string(),
            image: "fluent/fluent-bit:3.0".to_string(),
        }],
        labels: Default::default(),
        annotations: Default::default(),
    }
}

#[test]
fn test_daemonsets_state_lifecycle_and_generation_guard() {
    let mut state = DaemonSetsState::default();
    assert!(state.needs_load_for_cluster("ctx-a"));

    let cmd = state.begin_load_for_cluster("ctx-a");
    assert_eq!(
        cmd,
        ClusterBridgeCommand::LoadDaemonSets {
            cluster_id: "ctx-a".to_string(),
            generation: 1,
        }
    );
    assert_eq!(state.status, DaemonSetsLoadStatus::Loading);
    assert!(state.table.loading);
    assert!(!state.needs_load_for_cluster("ctx-a"));

    // Stale cluster or generation is rejected.
    assert!(!state.apply_loaded(
        "ctx-other",
        1,
        vec![sample_daemonset("wrong-cluster", "default")],
    ));
    assert!(!state.apply_loaded("ctx-a", 99, vec![sample_daemonset("wrong-gen", "default")],));
    assert!(state.daemonsets.is_empty());

    // Matching cluster and generation is accepted.
    assert!(state.apply_loaded("ctx-a", 1, vec![sample_daemonset("fluent-bit", "logging")],));
    assert_eq!(state.status, DaemonSetsLoadStatus::Loaded);
    assert!(!state.table.loading);
    assert_eq!(state.daemonsets.len(), 1);
    assert_eq!(state.daemonsets[0].name, "fluent-bit");

    // Refresh retains cached rows while loading.
    let refresh = state.begin_refresh();
    assert_eq!(
        refresh,
        Some(ClusterBridgeCommand::LoadDaemonSets {
            cluster_id: "ctx-a".to_string(),
            generation: 2,
        })
    );
    assert_eq!(state.status, DaemonSetsLoadStatus::Loading);
    assert_eq!(state.daemonsets.len(), 1);

    assert!(state.apply_failed("ctx-a", 2, "timeout".to_string()));
    assert_eq!(state.status, DaemonSetsLoadStatus::Error);
    assert_eq!(state.error_message.as_deref(), Some("timeout"));

    // Reset for new cluster clears rows, selection, and returns to Idle.
    state.reset_for_cluster("ctx-b");
    assert_eq!(state.cluster_id.as_deref(), Some("ctx-b"));
    assert_eq!(state.status, DaemonSetsLoadStatus::Idle);
    assert!(state.daemonsets.is_empty());
    assert!(state.error_message.is_none());
    assert!(state.table.selected_row_key.is_none());
    assert!(state.needs_load_for_cluster("ctx-b"));

    // Disconnect clears cluster_id and invalidates in-flight replies.
    let gen_before_disconnect = state.generation;
    state.reset_for_disconnected();
    assert!(state.cluster_id.is_none());
    assert_eq!(state.status, DaemonSetsLoadStatus::Idle);
    assert!(state.generation > gen_before_disconnect);
}

fn sample_pod(name: &str, namespace: &str) -> PodInfo {
    PodInfo {
        name: name.to_string(),
        namespace: namespace.to_string(),
        status: "Running".to_string(),
        age: "5m".to_string(),
        cpu: Some("100m".to_string()),
        memory: Some("128Mi".to_string()),
        cpu_cores: Some(0.1),
        memory_bytes: Some(134_217_728.0),
        cpu_pct: None,
        memory_pct: None,
        node: Some("node-1".to_string()),
        restarts: 0,
        images: vec!["nginx:latest".to_string()],
        labels: Default::default(),
        annotations: Default::default(),
        ip: Some("10.0.0.2".to_string()),
        node_ip: Some("192.168.1.2".to_string()),
        controlled_by: None,
        qos_class: Some("Burstable".to_string()),
        containers: vec![],
    }
}

#[test]
fn test_pods_state_lifecycle_and_generation_guard() {
    let mut state = PodsState::default();
    assert!(state.needs_load_for_cluster("ctx-a"));

    let cmd_a = state.begin_load_for_cluster("ctx-a");
    assert_eq!(
        cmd_a,
        ClusterBridgeCommand::LoadPods {
            cluster_id: "ctx-a".to_string(),
            generation: 1,
        }
    );
    assert_eq!(state.status, PodsLoadStatus::Loading);
    assert!(state.table.loading);
    assert!(!state.needs_load_for_cluster("ctx-a"));

    assert!(!state.apply_loaded("ctx-b", 1, vec![sample_pod("wrong-cluster", "default")]));
    assert!(!state.apply_loaded("ctx-a", 99, vec![sample_pod("wrong-gen", "default")]));
    assert!(!state.apply_failed("ctx-a", 99, "stale-err".to_string()));
    assert!(state.pods.is_empty());

    assert!(state.apply_loaded("ctx-a", 1, vec![sample_pod("web-0", "default")]));
    assert_eq!(state.status, PodsLoadStatus::Loaded);
    assert!(!state.table.loading);
    assert_eq!(state.pods.len(), 1);
    assert_eq!(state.pods[0].name, "web-0");

    state.table.selected_row_key = Some("default/web-0".to_string());
    let refresh_cmd = state.begin_refresh().expect("refresh command");
    assert_eq!(
        refresh_cmd,
        ClusterBridgeCommand::LoadPods {
            cluster_id: "ctx-a".to_string(),
            generation: 2,
        }
    );
    assert_eq!(state.status, PodsLoadStatus::Loading);
    assert!(!state.table.loading);
    assert_eq!(state.pods.len(), 1);

    // Switching cluster clears old pods and enables loading skeleton.
    let switch_cmd = state.begin_load_for_cluster("ctx-b");
    assert_eq!(
        switch_cmd,
        ClusterBridgeCommand::LoadPods {
            cluster_id: "ctx-b".to_string(),
            generation: 3,
        }
    );
    assert!(state.pods.is_empty());
    assert!(state.table.selected_row_key.is_none());
    assert!(state.table.loading);

    assert!(state.apply_failed("ctx-b", 3, "timeout".to_string()));
    assert_eq!(state.status, PodsLoadStatus::Error);
    assert_eq!(state.error_message.as_deref(), Some("timeout"));

    state.reset_for_cluster("ctx-c");
    assert_eq!(state.cluster_id.as_deref(), Some("ctx-c"));
    assert_eq!(state.status, PodsLoadStatus::Idle);
    assert!(state.pods.is_empty());
    assert!(state.error_message.is_none());
    assert!(state.needs_load_for_cluster("ctx-c"));

    let gen_before_disconnect = state.generation;
    state.reset_for_disconnected();
    assert!(state.cluster_id.is_none());
    assert_eq!(state.status, PodsLoadStatus::Idle);
    assert!(state.generation > gen_before_disconnect);
}

fn sample_node(name: &str, status: &str, is_cordoned: bool) -> NodeInfo {
    NodeInfo {
        name: name.to_string(),
        status: status.to_string(),
        role: "worker".to_string(),
        version: "v1.30.2".to_string(),
        cpu_pct: 25.0,
        cpu_used: "1".to_string(),
        cpu_total: "4".to_string(),
        mem_pct: 50.0,
        mem_used: "8".to_string(),
        mem_total: "16".to_string(),
        pods_count: 12,
        pods_limit: 110,
        uptime: "4d".to_string(),
        created_at: None,
        labels: Vec::new(),
        labels_map: Default::default(),
        annotations: Default::default(),
        is_cordoned,
        node_info: None,
        addresses: Vec::new(),
        conditions: Vec::new(),
        taints: Vec::new(),
        capacity: None,
        allocatable: None,
        images_count: 0,
    }
}

#[test]
fn test_nodes_state_tracks_generations_refresh_and_cluster_switches() {
    let mut state = NodesState::default();
    assert!(state.needs_load_for_cluster("ctx-a"));

    let cmd_a = state.begin_load_for_cluster("ctx-a");
    assert_eq!(
        cmd_a,
        ClusterBridgeCommand::LoadNodes {
            cluster_id: "ctx-a".to_string(),
            generation: 1,
        }
    );
    assert_eq!(state.status, NodesLoadStatus::Loading);
    assert!(state.table.loading);
    assert!(!state.needs_load_for_cluster("ctx-a"));

    // Stale cluster or generation is ignored.
    assert!(!state.apply_loaded(
        "ctx-b",
        1,
        vec![sample_node("wrong-cluster", "Ready", false)]
    ));
    assert!(!state.apply_loaded("ctx-a", 99, vec![sample_node("wrong-gen", "Ready", false)]));
    assert!(!state.apply_failed("ctx-b", 1, "wrong-cluster".to_string()));
    assert!(!state.apply_failed("ctx-a", 99, "wrong-gen".to_string()));
    assert!(state.nodes.is_empty());

    // Matching (cluster_id, generation) succeeds.
    assert!(state.apply_loaded("ctx-a", 1, vec![sample_node("node-1", "Ready", false)]));
    assert_eq!(state.status, NodesLoadStatus::Loaded);
    assert!(!state.table.loading);
    assert_eq!(state.nodes.len(), 1);
    assert_eq!(state.nodes[0].name, "node-1");

    // Refresh keeps existing rows while loading.
    state.table.selected_row_key = Some("node-1".to_string());
    let refresh_cmd = state.begin_refresh().expect("refresh command");
    assert_eq!(
        refresh_cmd,
        ClusterBridgeCommand::LoadNodes {
            cluster_id: "ctx-a".to_string(),
            generation: 2,
        }
    );
    assert_eq!(state.status, NodesLoadStatus::Loading);
    assert!(!state.table.loading);
    assert_eq!(state.nodes.len(), 1);

    assert!(state.apply_failed("ctx-a", 2, "timeout".to_string()));
    assert_eq!(state.status, NodesLoadStatus::Error);
    assert_eq!(state.error_message.as_deref(), Some("timeout"));

    // Reset for new cluster clears rows, selection, and returns to Idle.
    state.reset_for_cluster("ctx-b");
    assert_eq!(state.cluster_id.as_deref(), Some("ctx-b"));
    assert_eq!(state.status, NodesLoadStatus::Idle);
    assert!(state.nodes.is_empty());
    assert!(state.error_message.is_none());
    assert!(state.table.selected_row_key.is_none());
    assert!(state.needs_load_for_cluster("ctx-b"));

    // Disconnect clears cluster_id and invalidates in-flight replies.
    let gen_before_disconnect = state.generation;
    state.reset_for_disconnected();
    assert!(state.cluster_id.is_none());
    assert_eq!(state.status, NodesLoadStatus::Idle);
    assert!(state.generation > gen_before_disconnect);
}

#[test]
fn test_namespaces_view_state_and_filter_needs_load() {
    let mut filter = NamespaceFilterState::default();
    assert!(filter.needs_load_for_cluster("ctx-a"));

    filter.begin_load_for_cluster("ctx-a");
    assert!(!filter.needs_load_for_cluster("ctx-a"));
    assert!(filter.needs_load_for_cluster("ctx-b"));

    let mut view_state = NamespacesViewState::default();
    view_state.table.selected_row_key = Some("default".into());
    view_state.table.loading = true;

    view_state.reset_for_cluster();
    assert!(view_state.table.selected_row_key.is_none());
    assert!(!view_state.table.loading);

    view_state.table.selected_row_key = Some("kube-system".into());
    view_state.table.loading = true;

    view_state.reset_for_disconnected();
    assert!(view_state.table.selected_row_key.is_none());
    assert!(!view_state.table.loading);
}

fn sample_event(uid: &str, event_type: &str, reason: &str, namespace: &str) -> EventInfo {
    EventInfo {
        uid: uid.to_string(),
        name: String::new(),
        time: "2m".to_string(),
        r#type: event_type.to_string(),
        reason: reason.to_string(),
        object_name: "api-pod".to_string(),
        object_kind: "Pod".to_string(),
        message: "Event message".to_string(),
        namespace: namespace.to_string(),
        source: "kubelet".to_string(),
        first_seen: "Nov 15, 2026, 07:00 PM".to_string(),
        last_seen: "Nov 15, 2026, 07:05 PM".to_string(),
        count: 1,
        labels: Default::default(),
        annotations: Default::default(),
    }
}

#[test]
fn test_events_state_lifecycle_and_generation_guard() {
    let mut state = EventsState::default();
    assert!(state.needs_load_for_cluster("cluster-a"));

    let cmd = state.begin_load_for_cluster("cluster-a");
    assert_eq!(
        cmd,
        ClusterBridgeCommand::LoadEvents {
            cluster_id: "cluster-a".to_string(),
            generation: 1,
        }
    );
    assert_eq!(state.status, EventsLoadStatus::Loading);
    assert!(state.table.loading);
    assert!(!state.needs_load_for_cluster("cluster-a"));

    // Stale cluster or generation is ignored.
    assert!(!state.apply_loaded(
        "cluster-b",
        1,
        vec![sample_event(
            "ev-wrong-cluster",
            "Normal",
            "Scheduled",
            "default"
        )],
    ));
    assert!(!state.apply_loaded(
        "cluster-a",
        0,
        vec![sample_event(
            "ev-stale-gen",
            "Normal",
            "Scheduled",
            "default"
        )],
    ));
    assert!(!state.apply_failed("cluster-a", 0, "stale error".to_string()));
    assert!(state.events.is_empty());

    // Matching load succeeds.
    assert!(state.apply_loaded(
        "cluster-a",
        1,
        vec![sample_event("ev-1", "Warning", "BackOff", "default")],
    ));
    assert_eq!(state.status, EventsLoadStatus::Loaded);
    assert!(!state.table.loading);
    assert!(state.error_message.is_none());
    assert_eq!(state.events.len(), 1);
    assert_eq!(state.events[0].uid, "ev-1");

    // Refresh keeps existing rows while loading and handles failure.
    let refresh_cmd = state.begin_refresh().expect("refresh command");
    assert_eq!(
        refresh_cmd,
        ClusterBridgeCommand::LoadEvents {
            cluster_id: "cluster-a".to_string(),
            generation: 2,
        }
    );
    assert_eq!(state.status, EventsLoadStatus::Loading);
    assert!(!state.table.loading);
    assert!(state.apply_failed("cluster-a", 2, "timeout".to_string()));
    assert_eq!(state.status, EventsLoadStatus::Error);
    assert_eq!(state.error_message.as_deref(), Some("timeout"));
}

#[test]
fn test_events_state_cluster_switch_and_disconnect_reset() {
    let mut state = EventsState::default();
    let _ = state.begin_load_for_cluster("cluster-a");
    assert!(state.apply_loaded(
        "cluster-a",
        1,
        vec![sample_event("ev-1", "Warning", "BackOff", "default")],
    ));
    state.set_type_filter(EventTypeFilter::Warning);
    state.table.selected_row_key = Some("ev-1".to_string());
    assert_eq!(state.type_filter, EventTypeFilter::Warning);

    state.reset_for_cluster("cluster-b");
    assert_eq!(state.cluster_id.as_deref(), Some("cluster-b"));
    assert_eq!(state.status, EventsLoadStatus::Idle);
    assert!(state.events.is_empty());
    assert_eq!(state.type_filter, EventTypeFilter::All);
    assert!(state.table.selected_row_key.is_none());
    assert!(state.needs_load_for_cluster("cluster-b"));

    let gen_before = state.generation;
    state.set_type_filter(EventTypeFilter::Normal);
    state.table.selected_row_key = Some("ev-2".to_string());
    state.reset_for_disconnected();
    assert!(state.cluster_id.is_none());
    assert_eq!(state.status, EventsLoadStatus::Idle);
    assert!(state.events.is_empty());
    assert_eq!(state.type_filter, EventTypeFilter::All);
    assert!(state.table.selected_row_key.is_none());
    assert!(state.generation > gen_before);
}

#[test]
fn test_workspace_tabs_open_deduplicate_activate_and_cycle() {
    let mut tabs = WorkspaceTabsState::new();
    tabs.activate_cluster("cluster-a");
    assert_eq!(tabs.open_views(), vec![WorkspaceView::Overview]);
    assert_eq!(tabs.active_view(), Some(WorkspaceView::Overview));

    tabs.pending_scroll_to_active = false;
    tabs.open_tab(WorkspaceView::Pods);
    tabs.open_tab(WorkspaceView::Deployments);
    assert_eq!(
        tabs.open_views(),
        vec![
            WorkspaceView::Overview,
            WorkspaceView::Pods,
            WorkspaceView::Deployments,
        ]
    );
    assert_eq!(tabs.active_view(), Some(WorkspaceView::Deployments));
    assert!(tabs.pending_scroll_to_active);

    // Deduplicate existing view: activates without duplicating
    tabs.pending_scroll_to_active = false;
    tabs.open_tab(WorkspaceView::Pods);
    assert_eq!(
        tabs.open_views(),
        vec![
            WorkspaceView::Overview,
            WorkspaceView::Pods,
            WorkspaceView::Deployments,
        ]
    );
    assert_eq!(tabs.active_view(), Some(WorkspaceView::Pods));
    assert!(tabs.pending_scroll_to_active);

    // Cycle next / prev with wrap-around
    tabs.pending_scroll_to_active = false;
    tabs.activate_next_tab();
    assert_eq!(tabs.active_view(), Some(WorkspaceView::Deployments));
    assert!(tabs.pending_scroll_to_active);

    tabs.activate_next_tab();
    assert_eq!(tabs.active_view(), Some(WorkspaceView::Overview));

    tabs.pending_scroll_to_active = false;
    tabs.activate_prev_tab();
    assert_eq!(tabs.active_view(), Some(WorkspaceView::Deployments));
    assert!(tabs.pending_scroll_to_active);
}

#[test]
fn test_workspace_tabs_close_adjacent_and_empty_fallback() {
    let mut tabs = WorkspaceTabsState::new();
    tabs.activate_cluster("cluster-a");
    tabs.open_tab(WorkspaceView::Pods);
    tabs.open_tab(WorkspaceView::Deployments);
    tabs.open_tab(WorkspaceView::Nodes);
    // [Overview, Pods, Deployments, Nodes], active = Nodes

    // Closing an inactive tab keeps active_tab unchanged
    tabs.close_tab(WorkspaceView::Overview);
    assert_eq!(
        tabs.open_views(),
        vec![
            WorkspaceView::Pods,
            WorkspaceView::Deployments,
            WorkspaceView::Nodes,
        ]
    );
    assert_eq!(tabs.active_view(), Some(WorkspaceView::Nodes));

    // Closing rightmost active tab activates left neighbor
    tabs.close_active_tab();
    assert_eq!(
        tabs.open_views(),
        vec![WorkspaceView::Pods, WorkspaceView::Deployments]
    );
    assert_eq!(tabs.active_view(), Some(WorkspaceView::Deployments));

    // Closing middle active tab activates right neighbor
    tabs.open_tab(WorkspaceView::Nodes);
    tabs.set_active_tab(WorkspaceView::Deployments);
    tabs.close_tab(WorkspaceView::Deployments);
    assert_eq!(
        tabs.open_views(),
        vec![WorkspaceView::Pods, WorkspaceView::Nodes]
    );
    assert_eq!(tabs.active_view(), Some(WorkspaceView::Nodes));

    // Closing remaining tabs leads to empty state and hides bar
    assert!(tabs.is_bar_visible(true));
    tabs.close_active_tab();
    assert_eq!(tabs.open_views(), vec![WorkspaceView::Pods]);
    assert_eq!(tabs.active_view(), Some(WorkspaceView::Pods));
    assert!(tabs.is_bar_visible(true));

    tabs.close_active_tab();
    assert!(tabs.open_tabs().is_empty());
    assert_eq!(tabs.active_tab(), None);
    assert!(!tabs.is_bar_visible(true));
    assert!(!tabs.is_bar_visible(false));
}

#[test]
fn test_workspace_tabs_context_actions_and_drag_reorder() {
    let mut tabs = WorkspaceTabsState::new();
    tabs.activate_cluster("cluster-a");
    tabs.open_tab(WorkspaceView::Pods);
    tabs.open_tab(WorkspaceView::Deployments);
    tabs.open_tab(WorkspaceView::Nodes);
    // [Overview, Pods, Deployments, Nodes]

    tabs.move_tab_left(WorkspaceView::Deployments);
    assert_eq!(
        tabs.open_views(),
        vec![
            WorkspaceView::Overview,
            WorkspaceView::Deployments,
            WorkspaceView::Pods,
            WorkspaceView::Nodes,
        ]
    );

    tabs.move_tab_right(WorkspaceView::Deployments);
    assert_eq!(
        tabs.open_views(),
        vec![
            WorkspaceView::Overview,
            WorkspaceView::Pods,
            WorkspaceView::Deployments,
            WorkspaceView::Nodes,
        ]
    );

    assert_eq!(calculate_tab_drop_index(0, 2, TabDropPosition::Before), 1);
    assert_eq!(calculate_tab_drop_index(0, 2, TabDropPosition::After), 2);
    assert_eq!(calculate_tab_drop_index(3, 1, TabDropPosition::Before), 1);
    assert_eq!(calculate_tab_drop_index(3, 1, TabDropPosition::After), 2);

    let to_idx = calculate_tab_drop_index(0, 2, TabDropPosition::After);
    tabs.reorder_tab(0, to_idx);
    assert_eq!(
        tabs.open_views(),
        vec![
            WorkspaceView::Pods,
            WorkspaceView::Deployments,
            WorkspaceView::Overview,
            WorkspaceView::Nodes,
        ]
    );

    tabs.close_tabs_to_right(WorkspaceView::Deployments);
    assert_eq!(
        tabs.open_views(),
        vec![WorkspaceView::Pods, WorkspaceView::Deployments]
    );

    tabs.open_tab(WorkspaceView::Services);
    tabs.close_other_tabs(WorkspaceView::Deployments);
    assert_eq!(tabs.open_views(), vec![WorkspaceView::Deployments]);
    assert_eq!(tabs.active_view(), Some(WorkspaceView::Deployments));

    tabs.close_all_tabs();
    assert!(tabs.open_tabs().is_empty());
    assert_eq!(tabs.active_tab(), None);
}

#[test]
fn test_resolve_tab_drop_target_suppresses_noop_and_out_of_bounds_positions() {
    // Self drops
    assert_eq!(
        resolve_tab_drop_target(1, 1, TabDropPosition::Before, 4),
        None
    );
    assert_eq!(
        resolve_tab_drop_target(1, 1, TabDropPosition::After, 4),
        None
    );
    // Adjacent no-ops
    assert_eq!(
        resolve_tab_drop_target(1, 2, TabDropPosition::Before, 4),
        None
    );
    assert_eq!(
        resolve_tab_drop_target(1, 0, TabDropPosition::After, 4),
        None
    );
    // Valid moves
    assert_eq!(
        resolve_tab_drop_target(0, 2, TabDropPosition::Before, 4),
        Some((2, TabDropPosition::Before))
    );
    assert_eq!(calculate_tab_drop_index(0, 2, TabDropPosition::Before), 1);

    assert_eq!(
        resolve_tab_drop_target(0, 3, TabDropPosition::After, 4),
        Some((3, TabDropPosition::After))
    );
    assert_eq!(calculate_tab_drop_index(0, 3, TabDropPosition::After), 3);

    assert_eq!(
        resolve_tab_drop_target(3, 0, TabDropPosition::Before, 4),
        Some((0, TabDropPosition::Before))
    );
    assert_eq!(calculate_tab_drop_index(3, 0, TabDropPosition::Before), 0);

    // Interior After canonicalizes to next tab's Before so a single seam never has 2 indicators
    assert_eq!(
        resolve_tab_drop_target(3, 0, TabDropPosition::After, 4),
        Some((1, TabDropPosition::Before))
    );
    assert_eq!(
        resolve_tab_drop_target(3, 1, TabDropPosition::Before, 4),
        Some((1, TabDropPosition::Before))
    );
    assert_eq!(
        resolve_tab_drop_target(0, 2, TabDropPosition::After, 4),
        Some((3, TabDropPosition::Before))
    );

    // Out of bounds
    assert_eq!(
        resolve_tab_drop_target(0, 4, TabDropPosition::Before, 4),
        None
    );
    assert_eq!(
        resolve_tab_drop_target(4, 0, TabDropPosition::Before, 4),
        None
    );
}

#[test]
fn test_workspace_tabs_drag_drop_lifecycle_and_cancel_clears_indicator() {
    let mut tabs = WorkspaceTabsState::new();
    tabs.activate_cluster("cluster-a");
    tabs.open_tab(WorkspaceView::Pods);
    tabs.open_tab(WorkspaceView::Deployments);
    assert_eq!(
        tabs.open_views(),
        vec![
            WorkspaceView::Overview,
            WorkspaceView::Pods,
            WorkspaceView::Deployments,
        ]
    );

    tabs.dragging_index = Some(0);
    assert!(tabs.update_drop_target(2, TabDropPosition::Before));
    assert_eq!(tabs.drop_target, Some((2, TabDropPosition::Before)));

    assert!(tabs.clear_drop_target());
    assert_eq!(tabs.drop_target, None);
    assert_eq!(tabs.dragging_index, Some(0));

    assert!(tabs.update_drop_target(2, TabDropPosition::After));
    assert!(tabs.apply_drop(0, 2, TabDropPosition::Before));
    assert_eq!(
        tabs.open_views(),
        vec![
            WorkspaceView::Pods,
            WorkspaceView::Deployments,
            WorkspaceView::Overview,
        ]
    );
    assert_eq!(tabs.dragging_index, None);
    assert_eq!(tabs.drop_target, None);

    tabs.dragging_index = Some(1);
    tabs.update_drop_target(0, TabDropPosition::Before);
    assert!(tabs.clear_drag_state());
    assert_eq!(tabs.dragging_index, None);
    assert_eq!(tabs.drop_target, None);
    assert_eq!(
        tabs.open_views(),
        vec![
            WorkspaceView::Pods,
            WorkspaceView::Deployments,
            WorkspaceView::Overview,
        ]
    );
}

#[test]
fn test_workspace_tabs_per_cluster_isolation_and_config_hydration() {
    let mut config = OrbitConfig::default();
    config.update_workspace_tabs_for_cluster(
        "cluster-a",
        vec![
            WorkspaceView::Pods.id().to_string(),
            "nonexistent-view".to_string(),
            WorkspaceView::Deployments.id().to_string(),
        ],
        Some(WorkspaceView::Deployments.id().to_string()),
    );
    config.update_workspace_tabs_for_cluster("cluster-empty", Vec::new(), None);

    let mut tabs = WorkspaceTabsState::from_config(&config);

    // Cluster A hydrates valid view IDs and ignores unknown IDs
    assert_eq!(
        tabs.activate_cluster("cluster-a"),
        Some(WorkspaceView::Deployments)
    );
    assert_eq!(
        tabs.open_views(),
        vec![WorkspaceView::Pods, WorkspaceView::Deployments]
    );

    // Explicitly emptied cluster stays empty
    assert_eq!(tabs.activate_cluster("cluster-empty"), None);
    assert!(tabs.open_tabs().is_empty());

    // Never-visited cluster initializes with [Overview]
    assert_eq!(
        tabs.activate_cluster("cluster-new"),
        Some(WorkspaceView::Overview)
    );
    assert_eq!(tabs.open_views(), vec![WorkspaceView::Overview]);
    tabs.open_tab(WorkspaceView::Nodes);

    // Switching back to cluster A preserves its independent list
    assert_eq!(
        tabs.activate_cluster("cluster-a"),
        Some(WorkspaceView::Deployments)
    );
    assert_eq!(
        tabs.open_views(),
        vec![WorkspaceView::Pods, WorkspaceView::Deployments]
    );

    // Switching to cluster-new preserves its Nodes tab
    assert_eq!(
        tabs.activate_cluster("cluster-new"),
        Some(WorkspaceView::Nodes)
    );
    assert_eq!(
        tabs.open_views(),
        vec![WorkspaceView::Overview, WorkspaceView::Nodes]
    );
}

#[test]
fn test_open_logs_tab_deduplicates_by_kind_namespace_and_name() {
    let mut tabs = WorkspaceTabsState::new();
    tabs.activate_cluster("cluster-a");

    let api_default = LogsTabTarget {
        kind: "Deployment".to_string(),
        namespace: "default".to_string(),
        name: "api".to_string(),
    };
    let api_staging = LogsTabTarget {
        kind: "Deployment".to_string(),
        namespace: "staging".to_string(),
        name: "api".to_string(),
    };

    assert!(tabs.open_logs_tab(api_default.clone()));
    assert_eq!(tabs.open_tabs().len(), 2);
    assert_eq!(
        tabs.active_tab(),
        Some(WorkspaceTab::Logs(api_default.clone()))
    );

    // Switch away, then re-open same target: focuses without duplicating
    tabs.open_tab(WorkspaceView::Overview);
    assert!(!tabs.open_logs_tab(api_default.clone()));
    assert_eq!(tabs.open_tabs().len(), 2);
    assert_eq!(tabs.active_tab(), Some(WorkspaceTab::Logs(api_default)));

    // Different namespace opens a separate tab
    assert!(tabs.open_logs_tab(api_staging.clone()));
    assert_eq!(tabs.open_tabs().len(), 3);
    assert_eq!(tabs.active_tab(), Some(WorkspaceTab::Logs(api_staging)));
}

#[test]
fn test_close_logs_tabs_returns_closed_targets_across_all_close_actions() {
    let mut tabs = WorkspaceTabsState::new();
    tabs.activate_cluster("cluster-a");

    let t1 = LogsTabTarget {
        kind: "Deployment".to_string(),
        namespace: "default".to_string(),
        name: "api-1".to_string(),
    };
    let t2 = LogsTabTarget {
        kind: "Pod".to_string(),
        namespace: "default".to_string(),
        name: "pod-2".to_string(),
    };
    let t3 = LogsTabTarget {
        kind: "Job".to_string(),
        namespace: "batch".to_string(),
        name: "job-3".to_string(),
    };

    tabs.open_logs_tab(t1.clone());
    tabs.open_logs_tab(t2.clone());
    tabs.open_logs_tab(t3.clone());
    // [Overview, t1, t2, t3]

    let closed_right = tabs.close_tabs_to_right(WorkspaceTab::Logs(t1.clone()));
    assert_eq!(closed_right.logs, vec![t2.clone(), t3.clone()]);

    tabs.open_logs_tab(t2.clone());
    let closed_others = tabs.close_other_tabs(WorkspaceView::Overview);
    assert_eq!(closed_others.logs, vec![t1.clone(), t2.clone()]);

    tabs.open_logs_tab(t1.clone());
    let closed_single = tabs.close_tab(WorkspaceTab::Logs(t1.clone()));
    assert_eq!(closed_single.logs, vec![t1]);

    tabs.open_logs_tab(t2.clone());
    let closed_all = tabs.close_all_tabs();
    assert_eq!(closed_all.logs, vec![t2]);
}

#[test]
fn test_open_edit_tab_deduplicates_by_kind_namespace_and_name() {
    let mut tabs = WorkspaceTabsState::new();
    tabs.activate_cluster("cluster-a");

    let cm_default = EditTabTarget::new_edit("ConfigMap", Some("default".to_string()), "app-cfg");
    let cm_staging = EditTabTarget::new_edit("ConfigMap", Some("staging".to_string()), "app-cfg");

    assert!(tabs.open_edit_tab(cm_default.clone()));
    assert_eq!(tabs.open_tabs().len(), 2);
    assert_eq!(
        tabs.active_tab(),
        Some(WorkspaceTab::Edit(cm_default.clone()))
    );

    tabs.open_tab(WorkspaceView::Overview);
    assert!(!tabs.open_edit_tab(cm_default.clone()));
    assert_eq!(tabs.open_tabs().len(), 2);
    assert_eq!(tabs.active_tab(), Some(WorkspaceTab::Edit(cm_default)));

    assert!(tabs.open_edit_tab(cm_staging.clone()));
    assert_eq!(tabs.open_tabs().len(), 3);
    assert_eq!(tabs.active_tab(), Some(WorkspaceTab::Edit(cm_staging)));
}

#[test]
fn test_close_tab_variants_return_closed_edit_tabs_and_never_persist_edit_tabs() {
    let mut tabs = WorkspaceTabsState::new();
    tabs.activate_cluster("cluster-a");
    tabs.open_tab(WorkspaceView::ConfigMaps);

    let e1 = EditTabTarget::new_edit("ConfigMap", Some("default".to_string()), "cfg-1");
    let e2 = EditTabTarget::new_edit("Secret", Some("default".to_string()), "sec-2");
    let e3 = EditTabTarget::new_edit("StorageClass", None, "fast");

    tabs.open_edit_tab(e1.clone());
    tabs.open_edit_tab(e2.clone());
    tabs.open_edit_tab(e3.clone());

    assert_eq!(
        tabs.tabs_closed_by_close_right(&WorkspaceTab::Edit(e1.clone())),
        vec![e2.clone(), e3.clone()]
    );
    assert_eq!(
        tabs.tabs_closed_by_close_others(&WorkspaceTab::View(WorkspaceView::Overview)),
        vec![e1.clone(), e2.clone(), e3.clone()]
    );
    assert_eq!(
        tabs.all_open_edit_tabs(),
        vec![e1.clone(), e2.clone(), e3.clone()]
    );

    let Some(ClusterBridgeCommand::SaveWorkspaceTabs {
        open_tabs,
        active_tab,
        ..
    }) = tabs.persistence_command()
    else {
        panic!("expected SaveWorkspaceTabs command");
    };
    assert_eq!(
        open_tabs,
        vec![
            WorkspaceView::Overview.id().to_string(),
            WorkspaceView::ConfigMaps.id().to_string(),
        ]
    );
    assert_eq!(active_tab, None);

    let closed_right = tabs.close_tabs_to_right(WorkspaceTab::Edit(e1.clone()));
    assert_eq!(closed_right.edits, vec![e2.clone(), e3.clone()]);

    tabs.open_edit_tab(e2.clone());
    let closed_others = tabs.close_other_tabs(WorkspaceView::Overview);
    assert_eq!(closed_others.edits, vec![e1.clone(), e2.clone()]);

    tabs.open_edit_tab(e1.clone());
    let closed_single = tabs.close_tab(WorkspaceTab::Edit(e1.clone()));
    assert_eq!(closed_single.edits, vec![e1]);

    tabs.open_edit_tab(e2.clone());
    let closed_all = tabs.close_all_tabs();
    assert_eq!(closed_all.edits, vec![e2]);
}

#[test]
fn test_persist_workspace_tabs_excludes_ephemeral_logs_tabs() {
    let mut tabs = WorkspaceTabsState::new();
    tabs.activate_cluster("cluster-a");
    tabs.open_tab(WorkspaceView::Pods);
    tabs.open_logs_tab(LogsTabTarget {
        kind: "Deployment".to_string(),
        namespace: "default".to_string(),
        name: "api".to_string(),
    });

    let Some(ClusterBridgeCommand::SaveWorkspaceTabs {
        open_tabs,
        active_tab,
        ..
    }) = tabs.persistence_command()
    else {
        panic!("expected SaveWorkspaceTabs command");
    };

    assert_eq!(
        open_tabs,
        vec![
            WorkspaceView::Overview.id().to_string(),
            WorkspaceView::Pods.id().to_string(),
        ]
    );
    assert_eq!(active_tab, None);
}

#[test]
fn test_workspace_tabs_picker_search_filtering() {
    let mut tabs = WorkspaceTabsState::new();
    tabs.open_picker();
    assert!(tabs.picker_open);
    assert!(!tabs.filtered_picker_views().is_empty());

    tabs.handle_picker_search_key("d", Some("d"));
    tabs.handle_picker_search_key("e", Some("e"));
    tabs.handle_picker_search_key("p", Some("p"));
    tabs.handle_picker_search_key("l", Some("l"));
    let filtered = tabs.filtered_picker_views();
    assert!(filtered.contains(&WorkspaceView::Deployments));
    assert!(!filtered.contains(&WorkspaceView::Pods));

    tabs.handle_picker_search_key("backspace", None);
    tabs.handle_picker_search_key("backspace", None);
    tabs.handle_picker_search_key("backspace", None);
    tabs.handle_picker_search_key("backspace", None);
    assert_eq!(tabs.picker_query, "");

    // Filter by category label ("network")
    for ch in ["n", "e", "t", "w", "o", "r", "k"] {
        tabs.handle_picker_search_key(ch, Some(ch));
    }
    let net_filtered = tabs.filtered_picker_views();
    assert!(net_filtered.contains(&WorkspaceView::Services));
    assert!(net_filtered.contains(&WorkspaceView::Ingresses));

    tabs.handle_picker_search_key("escape", None);
    assert!(!tabs.picker_open);
    assert_eq!(tabs.picker_query, "");
}

#[test]
fn test_workspace_tabs_picker_handles_space_key_and_key_fallback_without_key_char() {
    let mut tabs = WorkspaceTabsState::new();
    tabs.open_picker();

    assert_eq!(
        tabs.handle_picker_key("p", None, false),
        PickerKeyAction::Updated
    );
    assert_eq!(
        tabs.handle_picker_key("o", None, false),
        PickerKeyAction::Updated
    );
    assert_eq!(
        tabs.handle_picker_key("d", None, false),
        PickerKeyAction::Updated
    );
    assert_eq!(
        tabs.handle_picker_key("space", None, false),
        PickerKeyAction::Updated
    );
    assert_eq!(tabs.picker_query, "pod ");

    // Shortcut-modified keys must be ignored and must not mutate picker_query
    assert_eq!(
        tabs.handle_picker_key("w", Some("w"), true),
        PickerKeyAction::Ignored
    );
    assert_eq!(tabs.picker_query, "pod ");
}

#[test]
fn test_workspace_tabs_picker_arrow_navigation_and_enter_selects_filtered_view() {
    let mut tabs = WorkspaceTabsState::new();
    tabs.open_picker();

    for ch in ["d", "e", "p", "l"] {
        assert_eq!(
            tabs.handle_picker_key(ch, Some(ch), false),
            PickerKeyAction::Updated
        );
    }
    assert_eq!(
        tabs.handle_picker_key("enter", None, false),
        PickerKeyAction::Selected(WorkspaceView::Deployments)
    );
    assert!(!tabs.picker_open);
    assert!(tabs.picker_query.is_empty());
    assert_eq!(tabs.picker_selected_index, 0);

    // Multi-match navigation wrapping with Down / Up
    tabs.open_picker();
    for ch in ["n", "e", "t", "w", "o", "r", "k"] {
        assert_eq!(
            tabs.handle_picker_key(ch, Some(ch), false),
            PickerKeyAction::Updated
        );
    }
    let filtered = tabs.filtered_picker_views();
    assert!(filtered.len() >= 2);
    assert_eq!(tabs.picker_selected_index, 0);

    // Up from 0 wraps to last item
    assert_eq!(
        tabs.handle_picker_key("up", None, false),
        PickerKeyAction::Updated
    );
    assert_eq!(tabs.picker_selected_index, filtered.len() - 1);

    // Down from last wraps back to 0
    assert_eq!(
        tabs.handle_picker_key("down", None, false),
        PickerKeyAction::Updated
    );
    assert_eq!(tabs.picker_selected_index, 0);

    // Down to index 1 and Enter selects filtered[1]
    assert_eq!(
        tabs.handle_picker_key("down", None, false),
        PickerKeyAction::Updated
    );
    assert_eq!(tabs.picker_selected_index, 1);
    assert_eq!(
        tabs.handle_picker_key("enter", None, false),
        PickerKeyAction::Selected(filtered[1])
    );
    assert!(!tabs.picker_open);
    assert_eq!(tabs.picker_selected_index, 0);

    // Zero matches + Enter keeps picker open
    tabs.open_picker();
    for ch in ["z", "z", "z", "z"] {
        tabs.handle_picker_key(ch, Some(ch), false);
    }
    assert!(tabs.filtered_picker_views().is_empty());
    assert_eq!(
        tabs.handle_picker_key("enter", None, false),
        PickerKeyAction::Updated
    );
    assert!(tabs.picker_open);
}

#[test]
fn test_workspace_tabs_picker_clear_query_resets_text_and_selection() {
    let mut tabs = WorkspaceTabsState::new();
    tabs.open_picker();
    tabs.handle_picker_key("n", Some("n"), false);
    tabs.handle_picker_key("down", None, false);
    assert_eq!(tabs.picker_query, "n");
    assert_eq!(tabs.picker_selected_index, 1);

    tabs.clear_picker_query();
    assert_eq!(tabs.picker_query, "");
    assert_eq!(tabs.picker_selected_index, 0);
    assert!(tabs.picker_open);
}

#[test]
fn test_workspace_tabs_set_picker_query_filters_and_resets_selection() {
    let mut tabs = WorkspaceTabsState::new();
    tabs.open_picker();
    tabs.picker_selected_index = 2;

    tabs.set_picker_query("pod".to_string());
    assert_eq!(tabs.picker_query, "pod");
    assert_eq!(tabs.picker_selected_index, 0);
    assert_eq!(
        tabs.filtered_picker_views(),
        vec![WorkspaceView::Pods, WorkspaceView::PodSecurity]
    );
}

#[test]
fn test_workspace_tabs_move_picker_selection_wraps_cyclically() {
    let mut tabs = WorkspaceTabsState::new();
    tabs.open_picker();
    let count = tabs.filtered_picker_views().len();
    assert!(count > 1);

    tabs.move_picker_selection(-1);
    assert_eq!(tabs.picker_selected_index, count - 1);

    tabs.move_picker_selection(1);
    assert_eq!(tabs.picker_selected_index, 0);
}

#[test]
fn test_services_state_lifecycle_and_generation_guard() {
    let mut state = ServicesState::default();
    assert_eq!(state.status, ServicesLoadStatus::Idle);
    assert!(state.needs_load_for_cluster("prod-ctx"));

    let cmd = state.begin_load_for_cluster("prod-ctx");
    assert_eq!(
        cmd,
        ClusterBridgeCommand::LoadServices {
            cluster_id: "prod-ctx".to_string(),
            generation: 1,
        }
    );
    assert_eq!(state.status, ServicesLoadStatus::Loading);
    assert!(state.table.loading);

    let sample = ServiceInfo {
        name: "api-svc".to_string(),
        namespace: "prod".to_string(),
        r#type: "ClusterIP".to_string(),
        cluster_ip: "10.96.0.10".to_string(),
        external_ip: "-".to_string(),
        ports: "80/TCP".to_string(),
        endpoints: "2 ready".to_string(),
        age: "1h".to_string(),
        session_affinity: "None".to_string(),
        internal_traffic_policy: None,
        created: String::new(),
        uid: "uid-1".to_string(),
        selector: Default::default(),
        labels: Default::default(),
        ports_list: Vec::new(),
        endpoints_list: Vec::new(),
        events: Vec::new(),
    };

    // Stale cluster or generation must be ignored
    assert!(!state.apply_loaded("other-ctx", 1, vec![sample.clone()]));
    assert!(!state.apply_loaded("prod-ctx", 99, vec![sample.clone()]));
    assert!(!state.apply_failed("prod-ctx", 99, "boom".to_string()));
    assert!(state.services.is_empty());

    // Matching generation updates state
    assert!(state.apply_loaded("prod-ctx", 1, vec![sample]));
    assert_eq!(state.status, ServicesLoadStatus::Loaded);
    assert_eq!(state.services.len(), 1);
    assert!(!state.table.loading);
    assert!(!state.needs_load_for_cluster("prod-ctx"));

    // Disconnect clears cluster_id and services
    state.reset_for_disconnected();
    assert_eq!(state.status, ServicesLoadStatus::Idle);
    assert!(state.cluster_id.is_none());
    assert!(state.services.is_empty());
}

#[test]
fn test_configmaps_state_lifecycle_and_stale_generation_guard() {
    let mut state = ConfigMapsState::default();
    assert_eq!(state.status, ConfigMapsLoadStatus::Idle);
    assert!(state.needs_load_for_cluster("ctx-a"));

    let cmd = state.begin_load_for_cluster("ctx-a");
    assert_eq!(
        cmd,
        ClusterBridgeCommand::LoadConfigMaps {
            cluster_id: "ctx-a".to_string(),
            generation: 1,
        }
    );
    assert_eq!(state.status, ConfigMapsLoadStatus::Loading);
    assert!(state.table.loading);

    let sample = ConfigMapInfo {
        name: "app-config".to_string(),
        namespace: "prod".to_string(),
        labels: Default::default(),
        annotations: 0,
        created: String::new(),
        age: "2h".to_string(),
        resource_version: "10".to_string(),
        immutable: false,
        keys_count: 2,
        size: "128 B".to_string(),
        mounted_pods: 1,
        used_by: Vec::new(),
        data: Default::default(),
    };

    // Stale generation or wrong cluster must be ignored
    assert!(!state.apply_loaded("ctx-b", 1, vec![sample.clone()]));
    assert!(!state.apply_loaded("ctx-a", 0, vec![sample.clone()]));
    assert!(!state.apply_failed("ctx-a", 0, "boom".to_string()));
    assert!(state.configmaps.is_empty());

    // Matching generation updates state
    assert!(state.apply_loaded("ctx-a", 1, vec![sample]));
    assert_eq!(state.status, ConfigMapsLoadStatus::Loaded);
    assert_eq!(state.configmaps.len(), 1);
    assert!(!state.table.loading);
    assert!(!state.needs_load_for_cluster("ctx-a"));

    // Disconnect clears cluster_id and configmaps
    state.reset_for_disconnected();
    assert_eq!(state.status, ConfigMapsLoadStatus::Idle);
    assert!(state.cluster_id.is_none());
    assert!(state.configmaps.is_empty());
}

#[test]
fn test_secrets_state_lifecycle_and_generation_guard() {
    let mut state = SecretsState::default();
    assert_eq!(state.status, SecretsLoadStatus::Idle);
    assert!(state.needs_load_for_cluster("ctx-a"));

    let cmd = state.begin_load_for_cluster("ctx-a");
    assert_eq!(
        cmd,
        ClusterBridgeCommand::LoadSecrets {
            cluster_id: "ctx-a".to_string(),
            generation: 1,
        }
    );
    assert_eq!(state.status, SecretsLoadStatus::Loading);
    assert!(state.table.loading);

    let sample = SecretInfo {
        name: "app-secret".to_string(),
        namespace: "prod".to_string(),
        labels: Default::default(),
        annotations: 0,
        created: String::new(),
        age: "2h".to_string(),
        resource_version: "10".to_string(),
        r#type: "Opaque".to_string(),
        immutable: false,
        keys_count: 1,
        size: "16 B".to_string(),
        mounted_pods: 1,
        used_by: Vec::new(),
        data: Default::default(),
    };

    // Stale generation or wrong cluster must be ignored
    assert!(!state.apply_loaded("ctx-b", 1, vec![sample.clone()]));
    assert!(!state.apply_loaded("ctx-a", 0, vec![sample.clone()]));
    assert!(!state.apply_failed("ctx-a", 0, "boom".to_string()));
    assert!(state.secrets.is_empty());

    // Matching generation updates state
    assert!(state.apply_loaded("ctx-a", 1, vec![sample]));
    assert_eq!(state.status, SecretsLoadStatus::Loaded);
    assert_eq!(state.secrets.len(), 1);
    assert!(!state.table.loading);
    assert!(!state.needs_load_for_cluster("ctx-a"));

    // Refresh + failure transitions to Error while retaining cached secrets
    let refresh_cmd = state.begin_refresh();
    assert_eq!(
        refresh_cmd,
        Some(ClusterBridgeCommand::LoadSecrets {
            cluster_id: "ctx-a".to_string(),
            generation: 2,
        })
    );
    assert_eq!(state.status, SecretsLoadStatus::Loading);
    assert!(!state.table.loading);
    assert!(state.apply_failed("ctx-a", 2, "forbidden".to_string()));
    assert_eq!(state.status, SecretsLoadStatus::Error);
    assert_eq!(state.error_message.as_deref(), Some("forbidden"));
    assert_eq!(state.secrets.len(), 1);

    // Reset for cluster clears secrets and returns to Idle
    state.reset_for_cluster("ctx-b");
    assert_eq!(state.status, SecretsLoadStatus::Idle);
    assert_eq!(state.cluster_id.as_deref(), Some("ctx-b"));
    assert!(state.secrets.is_empty());

    // Disconnect clears cluster_id and secrets
    state.reset_for_disconnected();
    assert_eq!(state.status, SecretsLoadStatus::Idle);
    assert!(state.cluster_id.is_none());
    assert!(state.secrets.is_empty());
}

#[test]
fn test_workloads_overview_state_lifecycle_and_stale_generation_guard() {
    use orbit_core::kubernetes::workloads_overview::{
        WorkloadHealthItem, WorkloadHealthStatus, WorkloadKindSnapshot,
    };

    let mut state = WorkloadsOverviewState::default();
    assert!(state.needs_load_for_cluster("ctx-a"));

    let cmd = state.begin_load_for_cluster("ctx-a");
    assert_eq!(
        cmd,
        ClusterBridgeCommand::LoadWorkloadsOverview {
            cluster_id: "ctx-a".to_string(),
            generation: 1,
        }
    );
    assert_eq!(state.status, WorkloadsOverviewLoadStatus::Loading);
    assert!(!state.needs_load_for_cluster("ctx-a"));
    assert!(state.needs_load_for_cluster("ctx-b"));

    let sample = WorkloadsOverviewSnapshot {
        pods: WorkloadKindSnapshot {
            items: vec![WorkloadHealthItem {
                namespace: "default".to_string(),
                status: WorkloadHealthStatus::Healthy,
            }],
            error: None,
        },
        ..Default::default()
    };

    // Stale cluster or generation must be ignored
    assert!(!state.apply_loaded("ctx-b", 1, sample.clone()));
    assert!(!state.apply_loaded("ctx-a", 0, sample.clone()));
    assert!(!state.apply_failed("ctx-a", 0, "stale".to_string()));
    assert!(state.snapshot.is_none());

    // Valid snapshot updates state
    assert!(state.apply_loaded("ctx-a", 1, sample.clone()));
    assert_eq!(state.status, WorkloadsOverviewLoadStatus::Loaded);
    assert_eq!(state.snapshot.as_ref(), Some(&sample));
    assert!(state.error_message.is_none());

    // Refresh preserves existing snapshot while loading
    let refresh = state.begin_refresh();
    assert_eq!(
        refresh,
        Some(ClusterBridgeCommand::LoadWorkloadsOverview {
            cluster_id: "ctx-a".to_string(),
            generation: 2,
        })
    );
    assert_eq!(state.status, WorkloadsOverviewLoadStatus::Loading);
    assert_eq!(state.snapshot.as_ref(), Some(&sample));

    // Failure on current generation sets Error and keeps existing snapshot
    assert!(state.apply_failed("ctx-a", 2, "network error".to_string()));
    assert_eq!(state.status, WorkloadsOverviewLoadStatus::Error);
    assert_eq!(state.error_message.as_deref(), Some("network error"));
    assert_eq!(state.snapshot.as_ref(), Some(&sample));

    // Reset for cluster clears snapshot and transitions to Idle
    state.reset_for_cluster("ctx-b");
    assert_eq!(state.status, WorkloadsOverviewLoadStatus::Idle);
    assert_eq!(state.cluster_id.as_deref(), Some("ctx-b"));
    assert!(state.snapshot.is_none());
    assert!(state.needs_load_for_cluster("ctx-b"));

    // Reset for disconnected clears cluster_id and snapshot
    state.reset_for_disconnected();
    assert_eq!(state.status, WorkloadsOverviewLoadStatus::Idle);
    assert!(state.cluster_id.is_none());
    assert!(state.snapshot.is_none());
}

fn sample_job(name: &str, namespace: &str) -> JobInfo {
    JobInfo {
        kind: "Job".to_string(),
        name: name.to_string(),
        namespace: namespace.to_string(),
        status: "Succeeded".to_string(),
        completions: "1/1".to_string(),
        duration: Some("30s".to_string()),
        age: "5m".to_string(),
        images: vec!["busybox:1.36".to_string()],
        containers: Vec::new(),
        labels: Default::default(),
        annotations: Default::default(),
    }
}

#[test]
fn test_jobs_state_lifecycle_and_generation_guard() {
    let mut state = JobsState::default();
    assert!(state.needs_load_for_cluster("ctx-a"));

    let cmd = state.begin_load_for_cluster("ctx-a");
    assert_eq!(
        cmd,
        ClusterBridgeCommand::LoadJobs {
            cluster_id: "ctx-a".to_string(),
            generation: 1,
        }
    );
    assert_eq!(state.status, JobsLoadStatus::Loading);
    assert!(state.table.loading);

    let job = sample_job("db-migrate", "prod");

    // Stale cluster or generation must be rejected
    assert!(!state.apply_loaded("ctx-other", 1, vec![job.clone()]));
    assert!(!state.apply_loaded("ctx-a", 99, vec![job.clone()]));
    assert!(!state.apply_failed("ctx-other", 1, "boom".to_string()));
    assert!(!state.apply_failed("ctx-a", 99, "boom".to_string()));
    assert!(state.jobs.is_empty());

    // Matching cluster and generation loads rows
    assert!(state.apply_loaded("ctx-a", 1, vec![job]));
    assert_eq!(state.status, JobsLoadStatus::Loaded);
    assert_eq!(state.jobs.len(), 1);
    assert!(!state.table.loading);
    assert!(!state.needs_load_for_cluster("ctx-a"));

    // Refresh increments generation while retaining cached rows
    let refresh = state.begin_refresh();
    assert_eq!(
        refresh,
        Some(ClusterBridgeCommand::LoadJobs {
            cluster_id: "ctx-a".to_string(),
            generation: 2,
        })
    );
    assert_eq!(state.status, JobsLoadStatus::Loading);
    assert!(!state.table.loading);
    assert_eq!(state.jobs.len(), 1);

    // Failure on generation 2 transitions to Error while retaining cached rows
    assert!(state.apply_failed("ctx-a", 2, "timeout".to_string()));
    assert_eq!(state.status, JobsLoadStatus::Error);
    assert_eq!(state.error_message.as_deref(), Some("timeout"));
    assert_eq!(state.jobs.len(), 1);

    // Reset for another cluster clears rows/selection/error and invalidates in-flight replies
    state.table.selected_row_key = Some("prod/db-migrate".to_string());
    state.reset_for_cluster("ctx-b");
    assert_eq!(state.status, JobsLoadStatus::Idle);
    assert_eq!(state.cluster_id.as_deref(), Some("ctx-b"));
    assert!(state.jobs.is_empty());
    assert!(state.error_message.is_none());
    assert!(state.table.selected_row_key.is_none());
    assert!(!state.apply_loaded("ctx-a", 2, vec![sample_job("stale", "prod")]));

    // Reset for disconnected clears cluster_id and rows
    state.reset_for_disconnected();
    assert_eq!(state.status, JobsLoadStatus::Idle);
    assert!(state.cluster_id.is_none());
    assert!(state.jobs.is_empty());
    assert!(state.error_message.is_none());
    assert!(state.table.selected_row_key.is_none());
}

fn sample_cronjob(name: &str, namespace: &str) -> CronJobInfo {
    CronJobInfo {
        kind: "CronJob".to_string(),
        name: name.to_string(),
        namespace: namespace.to_string(),
        schedule: "0 2 * * *".to_string(),
        suspend: false,
        active: 1,
        last_schedule: Some("5m ago".to_string()),
        age: "2d".to_string(),
        images: vec!["busybox:1.36".to_string()],
        containers: Vec::new(),
        labels: Default::default(),
        annotations: Default::default(),
    }
}

#[test]
fn test_cronjobs_state_lifecycle_and_generation_guard() {
    let mut state = CronJobsState::default();
    assert!(state.needs_load_for_cluster("ctx-a"));

    let cmd = state.begin_load_for_cluster("ctx-a");
    assert_eq!(
        cmd,
        ClusterBridgeCommand::LoadCronJobs {
            cluster_id: "ctx-a".to_string(),
            generation: 1,
        }
    );
    assert_eq!(state.status, CronJobsLoadStatus::Loading);
    assert!(state.table.loading);

    let cj = sample_cronjob("nightly-backup", "prod");

    // Stale cluster or generation must be rejected
    assert!(!state.apply_loaded("ctx-other", 1, vec![cj.clone()]));
    assert!(!state.apply_loaded("ctx-a", 99, vec![cj.clone()]));
    assert!(!state.apply_failed("ctx-other", 1, "boom".to_string()));
    assert!(!state.apply_failed("ctx-a", 99, "boom".to_string()));
    assert!(state.cronjobs.is_empty());

    // Matching cluster and generation loads rows
    assert!(state.apply_loaded("ctx-a", 1, vec![cj]));
    assert_eq!(state.status, CronJobsLoadStatus::Loaded);
    assert_eq!(state.cronjobs.len(), 1);
    assert!(!state.table.loading);
    assert!(!state.needs_load_for_cluster("ctx-a"));

    // Refresh increments generation while retaining cached rows
    let refresh = state.begin_refresh();
    assert_eq!(
        refresh,
        Some(ClusterBridgeCommand::LoadCronJobs {
            cluster_id: "ctx-a".to_string(),
            generation: 2,
        })
    );
    assert_eq!(state.status, CronJobsLoadStatus::Loading);
    assert!(!state.table.loading);
    assert_eq!(state.cronjobs.len(), 1);

    // Failure on generation 2 transitions to Error while retaining cached rows
    assert!(state.apply_failed("ctx-a", 2, "timeout".to_string()));
    assert_eq!(state.status, CronJobsLoadStatus::Error);
    assert_eq!(state.error_message.as_deref(), Some("timeout"));
    assert_eq!(state.cronjobs.len(), 1);

    // Reset for another cluster clears rows/selection/error and invalidates in-flight replies
    state.table.selected_row_key = Some("prod/nightly-backup".to_string());
    state.reset_for_cluster("ctx-b");
    assert_eq!(state.status, CronJobsLoadStatus::Idle);
    assert_eq!(state.cluster_id.as_deref(), Some("ctx-b"));
    assert!(state.cronjobs.is_empty());
    assert!(state.error_message.is_none());
    assert!(state.table.selected_row_key.is_none());
    assert!(!state.apply_loaded("ctx-a", 2, vec![sample_cronjob("stale", "prod")]));

    // Reset for disconnected clears cluster_id and rows
    state.reset_for_disconnected();
    assert_eq!(state.status, CronJobsLoadStatus::Idle);
    assert!(state.cluster_id.is_none());
    assert!(state.cronjobs.is_empty());
    assert!(state.error_message.is_none());
    assert!(state.table.selected_row_key.is_none());
}

fn sample_ingress(name: &str, namespace: &str) -> IngressInfo {
    IngressInfo {
        name: name.to_string(),
        namespace: namespace.to_string(),
        class_name: Some("nginx".to_string()),
        hosts: "app.example.com".to_string(),
        address: "34.120.0.1".to_string(),
        ports: "80, 443".to_string(),
        age: "2d".to_string(),
        created: "Nov 18, 2026, 10:00 AM".to_string(),
        uid: "uid-ing-1".to_string(),
        labels: Default::default(),
        annotations: Default::default(),
        rules_summary: vec!["app.example.com -> / (web-svc:80)".to_string()],
    }
}

#[test]
fn test_ingresses_state_lifecycle_and_generation_guard() {
    let mut state = IngressesState::default();
    assert!(state.needs_load_for_cluster("ctx-a"));

    let cmd = state.begin_load_for_cluster("ctx-a");
    assert_eq!(
        cmd,
        ClusterBridgeCommand::LoadIngresses {
            cluster_id: "ctx-a".to_string(),
            generation: 1,
        }
    );
    assert_eq!(state.status, IngressesLoadStatus::Loading);
    assert!(state.table.loading);

    let ing = sample_ingress("web-ingress", "prod");

    // Stale cluster or generation must be rejected
    assert!(!state.apply_loaded("ctx-other", 1, vec![ing.clone()]));
    assert!(!state.apply_loaded("ctx-a", 99, vec![ing.clone()]));
    assert!(!state.apply_failed("ctx-other", 1, "boom".to_string()));
    assert!(!state.apply_failed("ctx-a", 99, "boom".to_string()));
    assert!(state.ingresses.is_empty());

    // Matching cluster and generation loads rows
    assert!(state.apply_loaded("ctx-a", 1, vec![ing]));
    assert_eq!(state.status, IngressesLoadStatus::Loaded);
    assert_eq!(state.ingresses.len(), 1);
    assert!(!state.table.loading);
    assert!(!state.needs_load_for_cluster("ctx-a"));

    // Refresh increments generation while retaining cached rows
    let refresh = state.begin_refresh();
    assert_eq!(
        refresh,
        Some(ClusterBridgeCommand::LoadIngresses {
            cluster_id: "ctx-a".to_string(),
            generation: 2,
        })
    );
    assert_eq!(state.status, IngressesLoadStatus::Loading);
    assert!(!state.table.loading);
    assert_eq!(state.ingresses.len(), 1);

    // Failure on generation 2 transitions to Error while retaining cached rows
    assert!(state.apply_failed("ctx-a", 2, "timeout".to_string()));
    assert_eq!(state.status, IngressesLoadStatus::Error);
    assert_eq!(state.error_message.as_deref(), Some("timeout"));
    assert_eq!(state.ingresses.len(), 1);

    // Reset for another cluster clears rows/selection/error and invalidates in-flight replies
    state.table.selected_row_key = Some("prod/web-ingress".to_string());
    state.reset_for_cluster("ctx-b");
    assert_eq!(state.status, IngressesLoadStatus::Idle);
    assert_eq!(state.cluster_id.as_deref(), Some("ctx-b"));
    assert!(state.ingresses.is_empty());
    assert!(state.error_message.is_none());
    assert!(state.table.selected_row_key.is_none());
    assert!(!state.apply_loaded("ctx-a", 2, vec![sample_ingress("stale", "prod")]));

    // Reset for disconnected clears cluster_id and rows
    state.reset_for_disconnected();
    assert_eq!(state.status, IngressesLoadStatus::Idle);
    assert!(state.cluster_id.is_none());
    assert!(state.ingresses.is_empty());
    assert!(state.error_message.is_none());
    assert!(state.table.selected_row_key.is_none());
}

fn sample_persistent_volume(name: &str) -> PersistentVolumeInfo {
    PersistentVolumeInfo {
        name: name.to_string(),
        capacity: "20Gi".to_string(),
        access_mode: "ReadWriteOnce".to_string(),
        reclaim_policy: "Retain".to_string(),
        status: "Bound".to_string(),
        storage_class: "gp3".to_string(),
        age: "4d".to_string(),
        volume_mode: "Filesystem".to_string(),
        reason: None,
    }
}

#[test]
fn test_persistent_volumes_state_lifecycle_and_generation_guard() {
    let mut state = PersistentVolumesState::default();
    assert!(state.needs_load_for_cluster("ctx-a"));

    let cmd = state.begin_load_for_cluster("ctx-a");
    assert_eq!(
        cmd,
        ClusterBridgeCommand::LoadPersistentVolumes {
            cluster_id: "ctx-a".to_string(),
            generation: 1,
        }
    );
    assert_eq!(state.status, PersistentVolumesLoadStatus::Loading);
    assert!(state.table.loading);

    let pv = sample_persistent_volume("pv-data-01");

    // Stale cluster or generation must be rejected
    assert!(!state.apply_loaded("ctx-other", 1, vec![pv.clone()]));
    assert!(!state.apply_loaded("ctx-a", 99, vec![pv.clone()]));
    assert!(!state.apply_failed("ctx-other", 1, "boom".to_string()));
    assert!(!state.apply_failed("ctx-a", 99, "boom".to_string()));
    assert!(state.persistent_volumes.is_empty());

    // Matching cluster and generation loads rows
    assert!(state.apply_loaded("ctx-a", 1, vec![pv]));
    assert_eq!(state.status, PersistentVolumesLoadStatus::Loaded);
    assert_eq!(state.persistent_volumes.len(), 1);
    assert!(!state.table.loading);
    assert!(!state.needs_load_for_cluster("ctx-a"));

    // Refresh increments generation while retaining cached rows
    let refresh = state.begin_refresh();
    assert_eq!(
        refresh,
        Some(ClusterBridgeCommand::LoadPersistentVolumes {
            cluster_id: "ctx-a".to_string(),
            generation: 2,
        })
    );
    assert_eq!(state.status, PersistentVolumesLoadStatus::Loading);
    assert!(!state.table.loading);
    assert_eq!(state.persistent_volumes.len(), 1);

    // Failure on generation 2 transitions to Error while retaining cached rows
    assert!(state.apply_failed("ctx-a", 2, "timeout".to_string()));
    assert_eq!(state.status, PersistentVolumesLoadStatus::Error);
    assert_eq!(state.error_message.as_deref(), Some("timeout"));
    assert_eq!(state.persistent_volumes.len(), 1);

    // Reset for another cluster clears rows/selection/error and invalidates in-flight replies
    state.table.selected_row_key = Some("pv-data-01".to_string());
    state.reset_for_cluster("ctx-b");
    assert_eq!(state.status, PersistentVolumesLoadStatus::Idle);
    assert_eq!(state.cluster_id.as_deref(), Some("ctx-b"));
    assert!(state.persistent_volumes.is_empty());
    assert!(state.error_message.is_none());
    assert!(state.table.selected_row_key.is_none());
    assert!(!state.apply_loaded("ctx-a", 2, vec![sample_persistent_volume("stale")]));

    // Reset for disconnected clears cluster_id and rows
    state.reset_for_disconnected();
    assert_eq!(state.status, PersistentVolumesLoadStatus::Idle);
    assert!(state.cluster_id.is_none());
    assert!(state.persistent_volumes.is_empty());
    assert!(state.error_message.is_none());
    assert!(state.table.selected_row_key.is_none());
}

fn sample_persistent_volume_claim(name: &str, namespace: &str) -> PersistentVolumeClaimInfo {
    PersistentVolumeClaimInfo {
        name: name.to_string(),
        namespace: namespace.to_string(),
        status: "Bound".to_string(),
        volume: "pv-data-01".to_string(),
        capacity: "20Gi".to_string(),
        access_mode: "ReadWriteOnce".to_string(),
        storage_class: "gp3".to_string(),
        age: "4d".to_string(),
    }
}

#[test]
fn test_persistent_volume_claims_state_lifecycle_and_generation_guard() {
    let mut state = PersistentVolumeClaimsState::default();
    assert!(state.needs_load_for_cluster("ctx-a"));

    let cmd = state.begin_load_for_cluster("ctx-a");
    assert_eq!(
        cmd,
        ClusterBridgeCommand::LoadPersistentVolumeClaims {
            cluster_id: "ctx-a".to_string(),
            generation: 1,
        }
    );
    assert_eq!(state.status, PersistentVolumeClaimsLoadStatus::Loading);
    assert!(state.table.loading);

    let pvc = sample_persistent_volume_claim("data-pg-0", "prod");

    // Stale cluster or generation must be rejected
    assert!(!state.apply_loaded("ctx-other", 1, vec![pvc.clone()]));
    assert!(!state.apply_loaded("ctx-a", 99, vec![pvc.clone()]));
    assert!(!state.apply_failed("ctx-other", 1, "boom".to_string()));
    assert!(!state.apply_failed("ctx-a", 99, "boom".to_string()));
    assert!(state.persistent_volume_claims.is_empty());

    // Matching cluster and generation loads rows
    assert!(state.apply_loaded("ctx-a", 1, vec![pvc]));
    assert_eq!(state.status, PersistentVolumeClaimsLoadStatus::Loaded);
    assert_eq!(state.persistent_volume_claims.len(), 1);
    assert!(!state.table.loading);
    assert!(!state.needs_load_for_cluster("ctx-a"));

    // Refresh increments generation while retaining cached rows
    let refresh = state.begin_refresh();
    assert_eq!(
        refresh,
        Some(ClusterBridgeCommand::LoadPersistentVolumeClaims {
            cluster_id: "ctx-a".to_string(),
            generation: 2,
        })
    );
    assert_eq!(state.status, PersistentVolumeClaimsLoadStatus::Loading);
    assert!(!state.table.loading);
    assert_eq!(state.persistent_volume_claims.len(), 1);

    // Failure on generation 2 transitions to Error while retaining cached rows
    assert!(state.apply_failed("ctx-a", 2, "timeout".to_string()));
    assert_eq!(state.status, PersistentVolumeClaimsLoadStatus::Error);
    assert_eq!(state.error_message.as_deref(), Some("timeout"));
    assert_eq!(state.persistent_volume_claims.len(), 1);

    // Reset for another cluster clears rows/selection/error and invalidates in-flight replies
    state.table.selected_row_key = Some("prod/data-pg-0".to_string());
    state.reset_for_cluster("ctx-b");
    assert_eq!(state.status, PersistentVolumeClaimsLoadStatus::Idle);
    assert_eq!(state.cluster_id.as_deref(), Some("ctx-b"));
    assert!(state.persistent_volume_claims.is_empty());
    assert!(state.error_message.is_none());
    assert!(state.table.selected_row_key.is_none());
    assert!(!state.apply_loaded(
        "ctx-a",
        2,
        vec![sample_persistent_volume_claim("stale", "prod")]
    ));

    // Reset for disconnected clears cluster_id and rows
    state.reset_for_disconnected();
    assert_eq!(state.status, PersistentVolumeClaimsLoadStatus::Idle);
    assert!(state.cluster_id.is_none());
    assert!(state.persistent_volume_claims.is_empty());
    assert!(state.error_message.is_none());
    assert!(state.table.selected_row_key.is_none());
}

fn sample_network_policy(name: &str, namespace: &str) -> PolicyInfo {
    PolicyInfo {
        uid: format!("uid-{name}"),
        name: name.to_string(),
        r#type: "Network Policy".to_string(),
        scope: "Namespaced".to_string(),
        namespace: namespace.to_string(),
        status: "Enforced".to_string(),
        mode: "Ingress, Egress".to_string(),
        violations: 0,
        last_updated: "2d".to_string(),
        description: "Pods matching: app=api".to_string(),
        rules: "policyTypes:\n- Ingress\n".to_string(),
        kind: "NetworkPolicy".to_string(),
    }
}

#[test]
fn test_network_policies_state_lifecycle_and_generation_guard() {
    let mut state = NetworkPoliciesState::default();
    assert!(state.needs_load_for_cluster("ctx-a"));

    let cmd = state.begin_load_for_cluster("ctx-a");
    assert_eq!(
        cmd,
        ClusterBridgeCommand::LoadNetworkPolicies {
            cluster_id: "ctx-a".to_string(),
            generation: 1,
        }
    );
    assert_eq!(state.status, NetworkPoliciesLoadStatus::Loading);
    assert!(state.table.loading);

    let policy = sample_network_policy("allow-api", "prod");

    // Stale cluster or generation must be rejected
    assert!(!state.apply_loaded("ctx-other", 1, vec![policy.clone()]));
    assert!(!state.apply_loaded("ctx-a", 99, vec![policy.clone()]));
    assert!(!state.apply_failed("ctx-other", 1, "boom".to_string()));
    assert!(!state.apply_failed("ctx-a", 99, "boom".to_string()));
    assert!(state.network_policies.is_empty());

    // Matching cluster and generation loads rows
    assert!(state.apply_loaded("ctx-a", 1, vec![policy]));
    assert_eq!(state.status, NetworkPoliciesLoadStatus::Loaded);
    assert_eq!(state.network_policies.len(), 1);
    assert!(!state.table.loading);
    assert!(!state.needs_load_for_cluster("ctx-a"));

    // Refresh increments generation while retaining cached rows
    let refresh = state.begin_refresh();
    assert_eq!(
        refresh,
        Some(ClusterBridgeCommand::LoadNetworkPolicies {
            cluster_id: "ctx-a".to_string(),
            generation: 2,
        })
    );
    assert_eq!(state.status, NetworkPoliciesLoadStatus::Loading);
    assert!(!state.table.loading);
    assert_eq!(state.network_policies.len(), 1);

    // Failure on generation 2 transitions to Error while retaining cached rows
    assert!(state.apply_failed("ctx-a", 2, "timeout".to_string()));
    assert_eq!(state.status, NetworkPoliciesLoadStatus::Error);
    assert_eq!(state.error_message.as_deref(), Some("timeout"));
    assert_eq!(state.network_policies.len(), 1);

    // Reset for another cluster clears rows/selection/error and invalidates in-flight replies
    state.table.selected_row_key = Some("prod/allow-api".to_string());
    state.reset_for_cluster("ctx-b");
    assert_eq!(state.status, NetworkPoliciesLoadStatus::Idle);
    assert_eq!(state.cluster_id.as_deref(), Some("ctx-b"));
    assert!(state.network_policies.is_empty());
    assert!(state.error_message.is_none());
    assert!(state.table.selected_row_key.is_none());
    assert!(!state.apply_loaded("ctx-a", 2, vec![sample_network_policy("stale", "prod")]));

    // Reset for disconnected clears cluster_id and rows
    state.reset_for_disconnected();
    assert_eq!(state.status, NetworkPoliciesLoadStatus::Idle);
    assert!(state.cluster_id.is_none());
    assert!(state.network_policies.is_empty());
    assert!(state.error_message.is_none());
    assert!(state.table.selected_row_key.is_none());
}

fn sample_pod_security_policy(namespace: &str) -> PolicyInfo {
    PolicyInfo {
        uid: format!("uid-psa-{namespace}"),
        name: format!("psa-{namespace}"),
        r#type: "Pod Security".to_string(),
        scope: "Namespaced".to_string(),
        namespace: namespace.to_string(),
        status: "Enforced".to_string(),
        mode: "enforce: restricted".to_string(),
        violations: 0,
        last_updated: "5d".to_string(),
        description: "PSA: enforce=restricted".to_string(),
        rules: "pod-security.kubernetes.io/enforce: restricted\n".to_string(),
        kind: "Namespace".to_string(),
    }
}

fn sample_resource_quota_policy(name: &str, namespace: &str, kind: &str) -> PolicyInfo {
    PolicyInfo {
        uid: format!("uid-{namespace}-{name}"),
        name: name.to_string(),
        r#type: if kind == "LimitRange" {
            "Limit Range".to_string()
        } else {
            "Resource Quota".to_string()
        },
        scope: "Namespaced".to_string(),
        namespace: namespace.to_string(),
        status: "Enforced".to_string(),
        mode: "enforce".to_string(),
        violations: 0,
        last_updated: "1d".to_string(),
        description: "Resource limits (2/4 tracked)".to_string(),
        rules: "hard:\n  cpu: '4'\n".to_string(),
        kind: kind.to_string(),
    }
}

fn sample_hpa(name: &str, namespace: &str) -> HpaInfo {
    HpaInfo {
        kind: "HorizontalPodAutoscaler".to_string(),
        name: name.to_string(),
        namespace: namespace.to_string(),
        status: "Active".to_string(),
        scale_target_ref: orbit_core::kubernetes::models::HpaTargetRef {
            kind: "Deployment".to_string(),
            name: name.to_string(),
            api_version: None,
        },
        min_replicas: 1,
        max_replicas: 5,
        current_replicas: 2,
        desired_replicas: 2,
        metrics: Vec::new(),
        metrics_summary: Vec::new(),
        conditions: Vec::new(),
        last_scale_time: None,
        age: "1d".to_string(),
        created: String::new(),
        labels: Default::default(),
        annotations: Default::default(),
    }
}

fn sample_storage_class(name: &str) -> StorageClassInfo {
    StorageClassInfo {
        name: name.to_string(),
        provisioner: "kubernetes.io/aws-ebs".to_string(),
        reclaim_policy: "Delete".to_string(),
        volume_binding_mode: "Immediate".to_string(),
        allow_volume_expansion: true,
        age: "3d".to_string(),
    }
}

macro_rules! list_state_test {
    ($name:ident, $state:ident, $status:ident, $field:ident, $cmd:ident, $item:expr) => {
        #[test]
        fn $name() {
            let mut state = $state::default();
            assert!(state.needs_load_for_cluster("ctx-a"));
            let cmd = state.begin_load_for_cluster("ctx-a");
            assert_eq!(
                cmd,
                ClusterBridgeCommand::$cmd {
                    cluster_id: "ctx-a".to_string(),
                    generation: 1,
                }
            );
            assert_eq!(state.status, $status::Loading);
            assert!(state.table.loading);

            assert!(!state.apply_loaded("ctx-other", 1, vec![$item]));
            assert!(!state.apply_loaded("ctx-a", 99, vec![$item]));
            assert!(!state.apply_failed("ctx-a", 99, "stale".to_string()));

            assert!(state.apply_loaded("ctx-a", 1, vec![$item]));
            assert_eq!(state.status, $status::Loaded);
            assert_eq!(state.$field.len(), 1);
            assert!(!state.needs_load_for_cluster("ctx-a"));

            assert!(state.begin_refresh().is_some());
            assert!(state.apply_failed("ctx-a", 2, "forbidden".to_string()));
            assert_eq!(state.status, $status::Error);
            assert_eq!(state.error_message.as_deref(), Some("forbidden"));
            assert_eq!(state.$field.len(), 1);

            state.reset_for_cluster("ctx-b");
            assert_eq!(state.status, $status::Idle);
            assert!(state.$field.is_empty());
            state.reset_for_disconnected();
            assert!(state.cluster_id.is_none());
        }
    };
}

list_state_test!(
    test_hpas_state_load_success_error_and_stale_generation,
    HpasState,
    HpasLoadStatus,
    hpas,
    LoadHpas,
    sample_hpa("web", "prod")
);
list_state_test!(
    test_storage_classes_state_load_success_error_and_stale_generation,
    StorageClassesState,
    StorageClassesLoadStatus,
    classes,
    LoadStorageClasses,
    sample_storage_class("fast")
);
list_state_test!(
    test_security_overview_state_load_success_error_and_stale_generation,
    SecurityOverviewState,
    SecurityOverviewLoadStatus,
    policies,
    LoadSecurityOverview,
    sample_pod_security_policy("prod")
);
list_state_test!(
    test_admission_webhooks_state_load_success_error_and_stale_generation,
    AdmissionWebhooksState,
    AdmissionWebhooksLoadStatus,
    policies,
    LoadAdmissionWebhooks,
    sample_pod_security_policy("prod")
);

#[test]
fn test_cluster_list_views_load_apply_and_cluster_switch_reset() {
    let mut views = ClusterListViews::default();
    assert!(views.load_command(WorkspaceView::Pods, "ctx-a").is_none());
    let cmd = views.load_command(WorkspaceView::Hpas, "ctx-a");
    assert_eq!(
        cmd,
        Some(ClusterBridgeCommand::LoadHpas {
            cluster_id: "ctx-a".to_string(),
            generation: 1,
        })
    );
    assert!(views.apply_event(&ClusterBridgeEvent::HpasLoaded {
        cluster_id: "ctx-a".to_string(),
        generation: 1,
        hpas: vec![sample_hpa("web", "prod")],
    }));
    assert!(!views.apply_event(&ClusterBridgeEvent::NodesLoadFailed {
        cluster_id: "ctx-a".to_string(),
        generation: 1,
        message: "x".to_string(),
    }));
    assert_eq!(views.hpas.status, HpasLoadStatus::Loaded);

    let mut commands = Vec::new();
    views.on_cluster_connected(WorkspaceView::StorageClasses, "ctx-b", &mut commands);
    assert_eq!(commands.len(), 1);
    assert_eq!(views.hpas.status, HpasLoadStatus::Idle);
    assert!(views.hpas.hpas.is_empty());
    assert_eq!(
        views.admission_webhooks.status,
        AdmissionWebhooksLoadStatus::Idle
    );
    assert_eq!(
        views.storage_classes.status,
        StorageClassesLoadStatus::Loading
    );

    views.reset_for_disconnected();
    assert_eq!(views.storage_classes.status, StorageClassesLoadStatus::Idle);
    assert!(
        views
            .refresh_commands(WorkspaceView::Pods, "ctx-b")
            .is_empty()
    );
}

#[test]
fn test_pod_security_state_lifecycle_and_generation_guard() {
    let mut state = PodSecurityState::default();
    assert!(state.needs_load_for_cluster("ctx-a"));

    let cmd = state.begin_load_for_cluster("ctx-a");
    assert_eq!(
        cmd,
        ClusterBridgeCommand::LoadPodSecurity {
            cluster_id: "ctx-a".to_string(),
            generation: 1,
        }
    );
    assert_eq!(state.status, PodSecurityLoadStatus::Loading);
    assert!(state.table.loading);

    let policy = sample_pod_security_policy("prod");
    assert!(!state.apply_loaded("ctx-other", 1, vec![policy.clone()]));
    assert!(!state.apply_loaded("ctx-a", 99, vec![policy.clone()]));
    assert!(!state.apply_failed("ctx-other", 1, "err".to_string()));

    assert!(state.apply_loaded("ctx-a", 1, vec![policy]));
    assert_eq!(state.status, PodSecurityLoadStatus::Loaded);
    assert_eq!(state.policies.len(), 1);
    assert!(!state.table.loading);
    assert!(!state.needs_load_for_cluster("ctx-a"));

    let refresh = state.begin_refresh();
    assert_eq!(
        refresh,
        Some(ClusterBridgeCommand::LoadPodSecurity {
            cluster_id: "ctx-a".to_string(),
            generation: 2,
        })
    );
    assert!(!state.table.loading);
    assert!(state.apply_failed("ctx-a", 2, "forbidden".to_string()));
    assert_eq!(state.status, PodSecurityLoadStatus::Error);
    assert_eq!(state.error_message.as_deref(), Some("forbidden"));
    assert_eq!(state.policies.len(), 1);

    state.reset_for_cluster("ctx-b");
    assert_eq!(state.status, PodSecurityLoadStatus::Idle);
    assert_eq!(state.cluster_id.as_deref(), Some("ctx-b"));
    assert!(state.policies.is_empty());

    state.reset_for_disconnected();
    assert!(state.cluster_id.is_none());
    assert!(state.policies.is_empty());
}

#[test]
fn test_resource_quotas_state_lifecycle_kind_filter_and_generation_guard() {
    let mut state = ResourceQuotasState::default();
    assert_eq!(state.kind_filter, ResourceQuotaKindFilter::All);
    assert!(state.needs_load_for_cluster("ctx-a"));

    let cmd = state.begin_load_for_cluster("ctx-a");
    assert_eq!(
        cmd,
        ClusterBridgeCommand::LoadResourceQuotas {
            cluster_id: "ctx-a".to_string(),
            generation: 1,
        }
    );

    let rq = sample_resource_quota_policy("compute-quota", "prod", "ResourceQuota");
    let lr = sample_resource_quota_policy("default-limits", "prod", "LimitRange");
    assert!(!state.apply_loaded("ctx-a", 2, vec![rq.clone()]));
    assert!(state.apply_loaded("ctx-a", 1, vec![rq, lr]));
    assert_eq!(state.policies.len(), 2);

    state.set_kind_filter(ResourceQuotaKindFilter::LimitRange);
    assert_eq!(state.kind_filter, ResourceQuotaKindFilter::LimitRange);

    let refresh = state.begin_refresh();
    assert_eq!(
        refresh,
        Some(ClusterBridgeCommand::LoadResourceQuotas {
            cluster_id: "ctx-a".to_string(),
            generation: 2,
        })
    );
    assert!(state.apply_failed("ctx-a", 2, "timeout".to_string()));
    assert_eq!(state.status, ResourceQuotasLoadStatus::Error);

    // Switching cluster resets kind_filter to All
    state.reset_for_cluster("ctx-b");
    assert_eq!(state.kind_filter, ResourceQuotaKindFilter::All);
    assert!(state.policies.is_empty());

    state.set_kind_filter(ResourceQuotaKindFilter::ResourceQuota);
    state.reset_for_disconnected();
    assert_eq!(state.kind_filter, ResourceQuotaKindFilter::All);
    assert!(state.cluster_id.is_none());
}

#[test]
fn test_storage_overview_state_lifecycle_and_generation_guard() {
    let mut state = StorageOverviewState::default();
    assert!(state.needs_load_for_cluster("ctx-a"));

    let cmd = state.begin_load_for_cluster("ctx-a");
    assert_eq!(
        cmd,
        ClusterBridgeCommand::LoadStorageOverview {
            cluster_id: "ctx-a".to_string(),
            generation: 1,
        }
    );
    assert_eq!(state.status, StorageOverviewLoadStatus::Loading);

    let snapshot = StorageOverviewSnapshot::default();
    assert!(!state.apply_loaded("ctx-other", 1, snapshot.clone()));
    assert!(!state.apply_loaded("ctx-a", 99, snapshot.clone()));
    assert!(state.apply_loaded("ctx-a", 1, snapshot));
    assert_eq!(state.status, StorageOverviewLoadStatus::Loaded);
    assert!(state.snapshot.is_some());
    assert!(!state.needs_load_for_cluster("ctx-a"));

    let refresh = state.begin_refresh();
    assert_eq!(
        refresh,
        Some(ClusterBridgeCommand::LoadStorageOverview {
            cluster_id: "ctx-a".to_string(),
            generation: 2,
        })
    );
    assert!(state.apply_failed("ctx-a", 2, "rpc error".to_string()));
    assert_eq!(state.status, StorageOverviewLoadStatus::Error);
    assert_eq!(state.error_message.as_deref(), Some("rpc error"));
    assert!(state.snapshot.is_some());

    state.reset_for_cluster("ctx-b");
    assert_eq!(state.status, StorageOverviewLoadStatus::Idle);
    assert!(state.snapshot.is_none());

    state.reset_for_disconnected();
    assert!(state.cluster_id.is_none());
    assert!(state.snapshot.is_none());
}

#[test]
fn test_port_forwards_state_load_start_stop_and_clear_lifecycle() {
    let mut state = PortForwardsState::default();
    assert!(state.needs_load_for_cluster("ctx-a"));

    let cmd = state.begin_load_for_cluster("ctx-a");
    assert_eq!(
        cmd,
        ClusterBridgeCommand::LoadPortForwards {
            cluster_id: "ctx-a".to_string(),
            generation: 1,
        }
    );

    let pf1 = PersistedPortForward {
        id: "default/Service/api:8080:80".to_string(),
        cluster_id: "ctx-a".to_string(),
        namespace: "default".to_string(),
        kind: "Service".to_string(),
        name: "api".to_string(),
        local_port: 8080,
        remote_port: 80,
    };
    let pf2 = PersistedPortForward {
        id: "default/Pod/web:3000:3000".to_string(),
        cluster_id: "ctx-a".to_string(),
        namespace: "default".to_string(),
        kind: "Pod".to_string(),
        name: "web".to_string(),
        local_port: 3000,
        remote_port: 3000,
    };

    // Stale generation is ignored
    assert!(!state.apply_loaded("ctx-a", 99, vec![pf1.clone()]));
    assert!(state.apply_loaded("ctx-a", 1, vec![pf1.clone()]));
    assert_eq!(state.status, PortForwardsLoadStatus::Loaded);
    assert_eq!(state.port_forwards.len(), 1);
    assert!(!state.needs_load_for_cluster("ctx-a"));

    // apply_started deduplicates existing entry and adds new one
    assert!(state.apply_started("ctx-a", pf1.clone()));
    assert!(state.apply_started("ctx-a", pf2.clone()));
    assert_eq!(state.port_forwards.len(), 2);

    // apply_stopped cleans stopping_ids, selected_ids, and entry
    state.mark_stopping(&pf1.id);
    state.toggle_select(&pf1.id);
    assert!(state.apply_stopped("ctx-a", &pf1.id));
    assert!(!state.stopping_ids.contains(&pf1.id));
    assert!(!state.selected_ids.contains(&pf1.id));
    assert_eq!(state.port_forwards, vec![pf2]);

    // apply_cleared empties everything
    assert!(state.apply_cleared("ctx-a"));
    assert!(state.port_forwards.is_empty());
    assert!(state.selected_ids.is_empty());
}

#[test]
fn test_port_forwards_state_started_event_survives_pending_load() {
    let mut state = PortForwardsState::default();
    let load = state.begin_load_for_cluster("ctx-a");
    let pf = PersistedPortForward {
        id: "default/Deployment/api:8080:80".to_string(),
        cluster_id: "ctx-a".to_string(),
        namespace: "default".to_string(),
        kind: "Deployment".to_string(),
        name: "api".to_string(),
        local_port: 8080,
        remote_port: 80,
    };

    assert!(!state.apply_started("ctx-b", pf.clone()));
    assert!(state.apply_started("ctx-a", pf.clone()));
    assert!(state.apply_loaded("ctx-a", 1, Vec::new()));

    assert_eq!(state.port_forwards, vec![pf]);
    assert_eq!(state.status, PortForwardsLoadStatus::Loaded);
    assert_eq!(
        load,
        ClusterBridgeCommand::LoadPortForwards {
            cluster_id: "ctx-a".to_string(),
            generation: 1,
        }
    );
}

#[test]
fn test_port_forwards_state_operation_failure_does_not_cancel_pending_load_changes() {
    let mut state = PortForwardsState::default();
    let _ = state.begin_load_for_cluster("ctx-a");
    let pf = PersistedPortForward {
        id: "default/Deployment/api:8080:80".to_string(),
        cluster_id: "ctx-a".to_string(),
        namespace: "default".to_string(),
        kind: "Deployment".to_string(),
        name: "api".to_string(),
        local_port: 8080,
        remote_port: 80,
    };

    assert!(state.apply_started("ctx-a", pf.clone()));
    assert!(state.apply_failed("ctx-a", None, "another tunnel failed".to_string()));
    assert!(state.apply_loaded("ctx-a", 1, Vec::new()));

    assert_eq!(state.port_forwards, vec![pf]);
}

#[test]
fn test_port_forwards_state_pending_load_does_not_resurrect_stopped_or_cleared_entries() {
    let mut state = PortForwardsState::default();
    let _ = state.begin_load_for_cluster("ctx-a");
    let stopped = PersistedPortForward {
        id: "default/Service/stopped:8080:80".to_string(),
        cluster_id: "ctx-a".to_string(),
        namespace: "default".to_string(),
        kind: "Service".to_string(),
        name: "stopped".to_string(),
        local_port: 8080,
        remote_port: 80,
    };
    assert!(state.apply_stopped("ctx-a", &stopped.id));
    assert!(state.apply_loaded("ctx-a", 1, vec![stopped]));
    assert!(state.port_forwards.is_empty());

    let _ = state.begin_refresh();
    let stale = PersistedPortForward {
        id: "default/Service/cleared:8081:81".to_string(),
        cluster_id: "ctx-a".to_string(),
        namespace: "default".to_string(),
        kind: "Service".to_string(),
        name: "cleared".to_string(),
        local_port: 8081,
        remote_port: 81,
    };
    assert!(state.apply_cleared("ctx-a"));
    assert!(state.apply_loaded("ctx-a", 2, vec![stale]));
    assert!(state.port_forwards.is_empty());
}

#[test]
fn test_port_forwards_state_selection_and_local_port_collision() {
    let mut state = PortForwardsState::default();
    let _ = state.begin_load_for_cluster("ctx-a");
    let pf1 = PersistedPortForward {
        id: "default/Service/api:8080:80".to_string(),
        cluster_id: "ctx-a".to_string(),
        namespace: "default".to_string(),
        kind: "Service".to_string(),
        name: "api".to_string(),
        local_port: 8080,
        remote_port: 80,
    };
    let pf2 = PersistedPortForward {
        id: "default/Pod/web:9090:90".to_string(),
        cluster_id: "ctx-a".to_string(),
        namespace: "default".to_string(),
        kind: "Pod".to_string(),
        name: "web".to_string(),
        local_port: 9090,
        remote_port: 90,
    };
    assert!(state.apply_loaded("ctx-a", 1, vec![pf1.clone(), pf2.clone()]));
    assert!(state.has_local_port(8080));
    assert!(!state.has_local_port(7777));

    let visible = vec![pf1.id.clone(), pf2.id.clone()];
    state.toggle_select_all_visible(&visible);
    assert_eq!(state.selected_ids.len(), 2);
    state.toggle_select(&pf1.id);
    assert_eq!(state.selected_ids.len(), 1);
    state.toggle_select_all_visible(&visible);
    assert_eq!(state.selected_ids.len(), 2);
    state.toggle_select_all_visible(&visible);
    assert!(state.selected_ids.is_empty());
}

#[test]
fn test_exemplar_states_hydrate_table_preferences_and_switch_cluster_filters() {
    use orbit_core::config::{
        PersistedClusterTableFilters, PersistedSortDirection, PersistedTableConfig,
        PersistedTablePreferences,
    };
    use std::collections::HashMap;

    let mut prefs = PersistedTablePreferences::default();
    prefs.tables.insert(
        "pods".to_string(),
        PersistedTableConfig {
            page_size: Some(50),
            hidden_columns: vec!["node".to_string()],
            sort_column: Some("name".to_string()),
            sort_direction: Some(PersistedSortDirection::Asc),
            ..Default::default()
        },
    );
    let mut extra_a = HashMap::new();
    extra_a.insert("status".to_string(), "Running".to_string());
    let mut cluster_a = HashMap::new();
    cluster_a.insert(
        "pods".to_string(),
        PersistedClusterTableFilters {
            search_query: "api".to_string(),
            extra_filters: extra_a,
        },
    );
    prefs.clusters.insert("ctx-a".to_string(), cluster_a);

    let mut cluster_b = HashMap::new();
    cluster_b.insert(
        "pods".to_string(),
        PersistedClusterTableFilters {
            search_query: "worker".to_string(),
            extra_filters: HashMap::new(),
        },
    );
    prefs.clusters.insert("ctx-b".to_string(), cluster_b);

    let mut pods = PodsState::new();
    assert!(pods.table.pagination.enabled);
    let deps = DeploymentsState::new();
    assert!(deps.table.pagination.enabled);
    let svcs = ServicesState::new();
    assert!(svcs.table.pagination.enabled);
    let evs = EventsState::new();
    assert!(evs.table.pagination.enabled);

    pods.hydrate_table_preferences(Some("ctx-a"), &prefs, &[]);
    assert_eq!(pods.table.pagination.page_size, 50);
    assert_eq!(pods.table.filters.search_query, "api");

    // Switching cluster swaps per-cluster filters while preserving table config
    pods.hydrate_table_preferences(Some("ctx-b"), &prefs, &[]);
    assert_eq!(pods.table.pagination.page_size, 50);
    assert_eq!(pods.table.filters.search_query, "worker");
    assert!(pods.table.filters.extra_filters.is_empty());
}

#[test]
fn test_workloads_and_nodes_states_enable_pagination_and_hydrate_table_preferences() {
    use orbit_core::config::{
        PersistedClusterTableFilters, PersistedTableConfig, PersistedTablePreferences,
    };
    use std::collections::HashMap;

    let table_ids = [
        "daemonsets",
        "statefulsets",
        "replicasets",
        "jobs",
        "cronjobs",
        "hpas",
        "nodes",
    ];
    let mut prefs = PersistedTablePreferences::default();
    let mut cluster_a = HashMap::new();
    let mut cluster_b = HashMap::new();

    for id in table_ids {
        prefs.tables.insert(
            id.to_string(),
            PersistedTableConfig {
                page_size: Some(50),
                hidden_columns: vec!["age".to_string()],
                ..Default::default()
            },
        );
        let mut extra_a = HashMap::new();
        extra_a.insert("status".to_string(), "Running".to_string());
        cluster_a.insert(
            id.to_string(),
            PersistedClusterTableFilters {
                search_query: format!("{id}-a"),
                extra_filters: extra_a,
            },
        );
        cluster_b.insert(
            id.to_string(),
            PersistedClusterTableFilters {
                search_query: format!("{id}-b"),
                extra_filters: HashMap::new(),
            },
        );
    }
    prefs.clusters.insert("ctx-a".to_string(), cluster_a);
    prefs.clusters.insert("ctx-b".to_string(), cluster_b);

    let age_col = vec![
        crate::components::data_table::TableColumn::new("name", "Name").locked(true),
        crate::components::data_table::TableColumn::new("age", "Age"),
    ];

    macro_rules! assert_state_hydrates {
        ($state:expr, $id:expr) => {{
            let mut s = $state;
            assert!(
                s.table.pagination.enabled,
                "{} should enable pagination by default",
                $id
            );
            s.hydrate_table_preferences(Some("ctx-a"), &prefs, &age_col);
            assert_eq!(s.table.pagination.page_size, 50);
            assert!(s.table.hidden_columns.contains("age"));
            assert_eq!(s.table.filters.search_query, format!("{}-a", $id));
            assert_eq!(
                s.table
                    .filters
                    .extra_filters
                    .get("status")
                    .map(String::as_str),
                Some("Running")
            );
            s.hydrate_table_preferences(Some("ctx-b"), &prefs, &age_col);
            assert_eq!(s.table.pagination.page_size, 50);
            assert_eq!(s.table.filters.search_query, format!("{}-b", $id));
            assert!(s.table.filters.extra_filters.is_empty());
        }};
    }

    assert_state_hydrates!(DaemonSetsState::new(), "daemonsets");
    assert_state_hydrates!(StatefulSetsState::new(), "statefulsets");
    assert_state_hydrates!(ReplicaSetsState::new(), "replicasets");
    assert_state_hydrates!(JobsState::new(), "jobs");
    assert_state_hydrates!(CronJobsState::new(), "cronjobs");
    assert_state_hydrates!(HpasState::new(), "hpas");
    assert_state_hydrates!(NodesState::new(), "nodes");
}

#[test]
fn test_resource_state_begin_refresh_preserves_rows_and_sets_refreshing_flag() {
    use crate::components::data_table::TableBodyMode;

    // 1. PodsState: cold load -> loaded -> warm refresh -> fail (preserves rows) -> loaded
    let mut pods = PodsState::new();
    let cmd = pods.begin_load_for_cluster("ctx-a");
    let ClusterBridgeCommand::LoadPods { generation, .. } = cmd else {
        panic!("expected LoadPods");
    };
    assert!(pods.table.loading);
    assert!(!pods.table.refreshing);
    assert_eq!(pods.table.body_mode(0), TableBodyMode::LoadingSkeleton);

    assert!(pods.apply_loaded("ctx-a", generation, vec![sample_pod("web-1", "default")]));
    assert!(!pods.table.loading);
    assert!(!pods.table.refreshing);
    assert_eq!(pods.table.body_mode(pods.pods.len()), TableBodyMode::Rows);

    let refresh_cmd = pods.begin_refresh().expect("refresh command");
    let ClusterBridgeCommand::LoadPods { generation: g2, .. } = refresh_cmd else {
        panic!("expected LoadPods");
    };
    assert_eq!(pods.pods.len(), 1);
    assert!(!pods.table.loading);
    assert!(pods.table.refreshing);
    assert_eq!(
        pods.table.body_mode(pods.pods.len()),
        TableBodyMode::RefreshingRows
    );

    assert!(pods.apply_failed("ctx-a", g2, "timeout".to_string()));
    assert_eq!(
        pods.pods.len(),
        1,
        "warm refresh failure must preserve live rows"
    );
    assert!(!pods.table.loading);
    assert!(!pods.table.refreshing);
    assert!(pods.error_message.is_some());

    // 2. DeploymentsState
    let mut deps = DeploymentsState::new();
    let ClusterBridgeCommand::LoadDeployments {
        generation: dg1, ..
    } = deps.begin_load_for_cluster("ctx-a")
    else {
        panic!("expected LoadDeployments");
    };
    assert!(deps.apply_loaded("ctx-a", dg1, vec![sample_deployment("api", "default")]));
    let ClusterBridgeCommand::LoadDeployments {
        generation: dg2, ..
    } = deps.begin_refresh().expect("deployments refresh")
    else {
        panic!("expected LoadDeployments");
    };
    assert_eq!(deps.deployments.len(), 1);
    assert!(!deps.table.loading);
    assert!(deps.table.refreshing);
    assert_eq!(
        deps.table.body_mode(deps.deployments.len()),
        TableBodyMode::RefreshingRows
    );
    assert!(deps.apply_loaded(
        "ctx-a",
        dg2,
        vec![
            sample_deployment("api", "default"),
            sample_deployment("worker", "default"),
        ]
    ));
    assert_eq!(deps.deployments.len(), 2);
    assert!(!deps.table.loading);
    assert!(!deps.table.refreshing);
    assert!(deps.error_message.is_none());

    // 3. Macro-generated cluster_list_state! (HpasState)
    let mut hpas = HpasState::default();
    let ClusterBridgeCommand::LoadHpas {
        generation: hg1, ..
    } = hpas.begin_load_for_cluster("ctx-a")
    else {
        panic!("expected LoadHpas");
    };
    assert!(hpas.table.loading);
    assert!(!hpas.table.refreshing);
    assert!(hpas.apply_loaded("ctx-a", hg1, vec![sample_hpa("api-hpa", "default")]));
    let ClusterBridgeCommand::LoadHpas {
        generation: hg2, ..
    } = hpas.begin_refresh().expect("hpas refresh")
    else {
        panic!("expected LoadHpas");
    };
    assert_eq!(hpas.hpas.len(), 1);
    assert!(!hpas.table.loading);
    assert!(hpas.table.refreshing);
    assert_eq!(
        hpas.table.body_mode(hpas.hpas.len()),
        TableBodyMode::RefreshingRows
    );
    assert!(hpas.apply_failed("ctx-a", hg2, "rbac denied".to_string()));
    assert_eq!(hpas.hpas.len(), 1);
    assert!(!hpas.table.loading);
    assert!(!hpas.table.refreshing);
    assert!(hpas.error_message.is_some());
}

#[test]
fn deployments_and_pods_states_default_with_pagination_enabled() {
    use orbit_core::config::{
        PersistedSortDirection, PersistedTableConfig, PersistedTablePreferences,
    };

    let mut deployments = DeploymentsState::default();
    let mut pods = PodsState::default();
    assert!(deployments.table.pagination.enabled);
    assert!(pods.table.pagination.enabled);

    let mut prefs = PersistedTablePreferences::default();
    prefs.tables.insert(
        "deployments".to_string(),
        PersistedTableConfig {
            page_size: Some(25),
            hidden_columns: vec!["age".to_string()],
            sort_column: Some("name".to_string()),
            sort_direction: Some(PersistedSortDirection::Desc),
            ..Default::default()
        },
    );
    prefs.tables.insert(
        "pods".to_string(),
        PersistedTableConfig {
            page_size: Some(50),
            hidden_columns: vec!["node".to_string()],
            sort_column: Some("status".to_string()),
            sort_direction: Some(PersistedSortDirection::Asc),
            ..Default::default()
        },
    );

    deployments.hydrate_table_preferences(Some("ctx-a"), &prefs, &[]);
    pods.hydrate_table_preferences(Some("ctx-a"), &prefs, &[]);

    assert_eq!(deployments.table.pagination.page_size, 25);
    assert!(deployments.table.hidden_columns.contains("age"));
    assert_eq!(
        deployments
            .table
            .sort
            .as_ref()
            .map(|s| s.column_id.as_str()),
        Some("name")
    );
    assert_eq!(pods.table.pagination.page_size, 50);
    assert!(pods.table.hidden_columns.contains("node"));
    assert_eq!(
        pods.table.sort.as_ref().map(|s| s.column_id.as_str()),
        Some("status")
    );
}

#[test]
fn macro_generated_list_states_preserve_generation_guard_and_reset() {
    macro_rules! verify_state {
        ($state:ty, $status:ident, $field:ident, $cmd:ident, $item:expr) => {{
            let mut s = <$state>::default();
            assert!(s.needs_load_for_cluster("ctx-a"));
            let cmd = s.begin_load_for_cluster("ctx-a");
            assert_eq!(
                cmd,
                ClusterBridgeCommand::$cmd {
                    cluster_id: "ctx-a".to_string(),
                    generation: 1,
                }
            );
            assert_eq!(s.status, $status::Loading);
            assert!(s.table.loading);
            assert!(!s.apply_loaded("ctx-other", 1, vec![$item]));
            assert!(!s.apply_loaded("ctx-a", 99, vec![$item]));
            assert!(!s.apply_failed("ctx-a", 99, "stale".to_string()));

            assert!(s.apply_loaded("ctx-a", 1, vec![$item]));
            assert_eq!(s.status, $status::Loaded);
            assert_eq!(s.$field.len(), 1);
            assert!(!s.needs_load_for_cluster("ctx-a"));

            assert_eq!(
                s.begin_refresh(),
                Some(ClusterBridgeCommand::$cmd {
                    cluster_id: "ctx-a".to_string(),
                    generation: 2,
                })
            );
            assert!(s.apply_failed("ctx-a", 2, "timeout".to_string()));
            assert_eq!(s.status, $status::Error);
            assert_eq!(s.error_message.as_deref(), Some("timeout"));

            s.reset_for_cluster("ctx-b");
            assert_eq!(s.status, $status::Idle);
            assert_eq!(s.cluster_id.as_deref(), Some("ctx-b"));
            assert!(s.$field.is_empty());

            s.reset_for_disconnected();
            assert_eq!(s.status, $status::Idle);
            assert!(s.cluster_id.is_none());
            assert!(s.$field.is_empty());
        }};
    }

    verify_state!(
        StatefulSetsState,
        StatefulSetsLoadStatus,
        statefulsets,
        LoadStatefulSets,
        sample_statefulset("db", "prod")
    );
    verify_state!(
        NodesState,
        NodesLoadStatus,
        nodes,
        LoadNodes,
        sample_node("node-1", "Ready", false)
    );
    verify_state!(
        PodSecurityState,
        PodSecurityLoadStatus,
        policies,
        LoadPodSecurity,
        sample_pod_security_policy("prod")
    );
    verify_state!(
        DeploymentsState,
        DeploymentsLoadStatus,
        deployments,
        LoadDeployments,
        sample_deployment("api", "prod")
    );
    verify_state!(
        PodsState,
        PodsLoadStatus,
        pods,
        LoadPods,
        sample_pod("api-0", "prod")
    );
}

#[test]
fn workspace_resources_state_from_config_hydrates_namespace_selection() {
    let mut config = OrbitConfig::default();
    config.update_selected_namespaces_for_cluster_view(
        "ctx-prod",
        WorkspaceView::Pods.id(),
        vec!["payments".to_string(), "checkout".to_string()],
    );

    let resources = WorkspaceResourcesState::from_config(&config);
    assert_eq!(
        resources
            .namespaces
            .selected_by_view
            .get("ctx-prod")
            .and_then(|views| views.get(WorkspaceView::Pods.id())),
        Some(&vec!["payments".to_string(), "checkout".to_string()])
    );
    assert_eq!(resources.overview.status, OverviewLoadStatus::Idle);
    assert_eq!(resources.deployments.status, DeploymentsLoadStatus::Idle);
    assert_eq!(resources.pods.status, PodsLoadStatus::Idle);
    assert_eq!(resources.nodes.status, NodesLoadStatus::Idle);
    assert_eq!(resources.events.status, EventsLoadStatus::Idle);
    assert!(resources.deployments.table.pagination.enabled);
    assert!(resources.pods.table.pagination.enabled);
    assert!(resources.services.table.pagination.enabled);
    assert!(resources.events.table.pagination.enabled);
}

#[test]
fn workspace_resources_state_reset_all_for_disconnect_clears_every_view_state() {
    let mut resources = WorkspaceResourcesState::default();

    let _ = resources.overview.begin_load_for_cluster("ctx-a");
    assert!(
        resources
            .overview
            .apply_loaded("ctx-a", 1, ClusterOverviewSummary::default())
    );

    let _ = resources.deployments.begin_load_for_cluster("ctx-a");
    assert!(resources.deployments.apply_loaded(
        "ctx-a",
        1,
        vec![sample_deployment("api", "default")]
    ));

    let _ = resources.pods.begin_load_for_cluster("ctx-a");
    assert!(
        resources
            .pods
            .apply_loaded("ctx-a", 1, vec![sample_pod("api-0", "default")])
    );

    let _ = resources.nodes.begin_load_for_cluster("ctx-a");
    assert!(
        resources
            .nodes
            .apply_loaded("ctx-a", 1, vec![sample_node("node-1", "Ready", false)])
    );

    let _ = resources.events.begin_load_for_cluster("ctx-a");
    assert!(resources.events.apply_loaded(
        "ctx-a",
        1,
        vec![sample_event("ev-1", "Normal", "Started", "default")]
    ));

    let _ = resources.list_views.hpas.begin_load_for_cluster("ctx-a");
    assert!(resources.list_views.hpas.apply_loaded(
        "ctx-a",
        1,
        vec![sample_hpa("api-hpa", "default")]
    ));

    resources.reset_all_for_disconnect();

    assert_eq!(resources.overview.status, OverviewLoadStatus::Idle);
    assert!(resources.overview.cluster_id.is_none());
    assert!(resources.overview.summary.is_none());

    assert_eq!(resources.deployments.status, DeploymentsLoadStatus::Idle);
    assert!(resources.deployments.cluster_id.is_none());
    assert!(resources.deployments.deployments.is_empty());

    assert_eq!(resources.pods.status, PodsLoadStatus::Idle);
    assert!(resources.pods.cluster_id.is_none());
    assert!(resources.pods.pods.is_empty());

    assert_eq!(resources.nodes.status, NodesLoadStatus::Idle);
    assert!(resources.nodes.cluster_id.is_none());
    assert!(resources.nodes.nodes.is_empty());

    assert_eq!(resources.events.status, EventsLoadStatus::Idle);
    assert!(resources.events.cluster_id.is_none());
    assert!(resources.events.events.is_empty());

    assert_eq!(resources.list_views.hpas.status, HpasLoadStatus::Idle);
    assert!(resources.list_views.hpas.cluster_id.is_none());
    assert!(resources.list_views.hpas.hpas.is_empty());
}

#[test]
fn workspace_resources_state_load_command_dispatches_only_when_stale() {
    let mut resources = WorkspaceResourcesState::default();
    let switcher = ClusterSwitcherState {
        connection_state: ClusterConnectionState::Connected {
            cluster_id: "ctx-a".to_string(),
            display_name: "ctx-a".to_string(),
            k8s_version: Some("v1.30.0".to_string()),
        },
        ..ClusterSwitcherState::default()
    };

    assert!(
        resources
            .load_command_for_active_view(&switcher, None)
            .is_none()
    );

    let cmd = resources.load_command_for_active_view(&switcher, Some(WorkspaceView::Deployments));
    assert_eq!(
        cmd,
        Some(ClusterBridgeCommand::LoadDeployments {
            cluster_id: "ctx-a".to_string(),
            generation: 1,
        })
    );
    assert!(resources.deployments.apply_loaded("ctx-a", 1, Vec::new()));

    assert!(
        resources
            .load_command_for_active_view(&switcher, Some(WorkspaceView::Deployments))
            .is_none()
    );
}

#[test]
fn watch_resource_kind_maps_all_resource_views_and_excludes_non_table_views() {
    let watchable = [
        (WorkspaceView::Namespaces, WatchResourceKind::Namespaces),
        (WorkspaceView::Deployments, WatchResourceKind::Deployments),
        (WorkspaceView::StatefulSets, WatchResourceKind::StatefulSets),
        (WorkspaceView::DaemonSets, WatchResourceKind::DaemonSets),
        (WorkspaceView::ReplicaSets, WatchResourceKind::ReplicaSets),
        (WorkspaceView::Jobs, WatchResourceKind::Jobs),
        (WorkspaceView::CronJobs, WatchResourceKind::CronJobs),
        (WorkspaceView::Pods, WatchResourceKind::Pods),
        (WorkspaceView::Services, WatchResourceKind::Services),
        (WorkspaceView::Ingresses, WatchResourceKind::Ingresses),
        (WorkspaceView::ConfigMaps, WatchResourceKind::ConfigMaps),
        (WorkspaceView::Secrets, WatchResourceKind::Secrets),
        (
            WorkspaceView::PersistentVolumes,
            WatchResourceKind::PersistentVolumes,
        ),
        (
            WorkspaceView::PersistentVolumeClaims,
            WatchResourceKind::PersistentVolumeClaims,
        ),
        (
            WorkspaceView::StorageClasses,
            WatchResourceKind::StorageClasses,
        ),
        (WorkspaceView::Hpas, WatchResourceKind::Hpas),
        (
            WorkspaceView::NetworkPolicies,
            WatchResourceKind::NetworkPolicies,
        ),
        (WorkspaceView::PodSecurity, WatchResourceKind::PodSecurity),
        (
            WorkspaceView::ResourceQuotas,
            WatchResourceKind::ResourceQuotas,
        ),
        (
            WorkspaceView::AdmissionWebhooks,
            WatchResourceKind::AdmissionWebhooks,
        ),
        (
            WorkspaceView::SecurityOverview,
            WatchResourceKind::SecurityOverview,
        ),
        (WorkspaceView::Nodes, WatchResourceKind::Nodes),
        (WorkspaceView::Events, WatchResourceKind::Events),
    ];
    assert_eq!(watchable.len(), 23);
    for (view, kind) in watchable {
        assert_eq!(WatchResourceKind::from_workspace_view(view), Some(kind));
        assert_eq!(kind.workspace_view(), view);
    }

    for excluded in [
        WorkspaceView::Overview,
        WorkspaceView::WorkloadsOverview,
        WorkspaceView::StorageOverview,
        WorkspaceView::PortForward,
    ] {
        assert_eq!(WatchResourceKind::from_workspace_view(excluded), None);
    }
}

#[test]
fn pods_state_apply_watch_delta_preserves_metrics_and_selection() {
    use orbit_core::kubernetes::watchers::WatchItem;

    let mut state = PodsState::default();
    let _ = state.begin_load_for_cluster("ctx-a");
    state.watch_generation = 1;
    state.table.selected_row_key = Some("default/api-0".to_string());

    let mut pod_pending = sample_pod("api-0", "default");
    pod_pending.status = "Pending".to_string();
    pod_pending.cpu = None;
    pod_pending.memory = None;
    pod_pending.cpu_cores = None;
    pod_pending.memory_bytes = None;

    assert!(state.apply_pod_watch_update(
        "ctx-a",
        1,
        WatchUpdate::Delta(vec![WatchItem {
            key: "default/api-0".to_string(),
            action: WatchAction::Applied,
            item: pod_pending,
        }]),
    ));
    let rev_after_insert = state.data_revision;

    assert!(state.apply_pod_metrics_batch(
        "ctx-a",
        1,
        &[PodMetricItem {
            name: "api-0".to_string(),
            namespace: "default".to_string(),
            cpu: "120m".to_string(),
            memory: "64Mi".to_string(),
            cpu_cores: Some(0.12),
            memory_bytes: Some(67_108_864.0),
        }],
    ));
    assert!(state.data_revision > rev_after_insert);
    let rev_after_metrics = state.data_revision;

    let mut pod_running = sample_pod("api-0", "default");
    pod_running.status = "Running".to_string();
    pod_running.cpu = None;
    pod_running.memory = None;
    pod_running.cpu_cores = None;
    pod_running.memory_bytes = None;

    assert!(state.apply_pod_watch_update(
        "ctx-a",
        1,
        WatchUpdate::Delta(vec![WatchItem {
            key: "default/api-0".to_string(),
            action: WatchAction::Applied,
            item: pod_running,
        }]),
    ));
    assert_eq!(state.pods.len(), 1);
    assert_eq!(state.pods[0].status, "Running");
    assert_eq!(state.pods[0].cpu.as_deref(), Some("120m"));
    assert_eq!(state.pods[0].memory.as_deref(), Some("64Mi"));
    assert_eq!(
        state.table.selected_row_key.as_deref(),
        Some("default/api-0")
    );
    assert!(state.data_revision > rev_after_metrics);
}

#[test]
fn pods_state_apply_watch_delete_uses_swap_remove_and_keeps_index_consistent() {
    use orbit_core::kubernetes::watchers::WatchItem;

    let mut state = PodsState::default();
    let _ = state.begin_load_for_cluster("ctx-a");
    state.watch_generation = 1;

    assert!(state.apply_pod_watch_update(
        "ctx-a",
        1,
        WatchUpdate::Reset(vec![
            ("default/pod-a".to_string(), sample_pod("pod-a", "default")),
            ("default/pod-b".to_string(), sample_pod("pod-b", "default")),
            ("default/pod-c".to_string(), sample_pod("pod-c", "default")),
        ]),
    ));
    assert_eq!(state.pods.len(), 3);
    assert_eq!(state.key_index.len(), 3);

    assert!(state.apply_pod_watch_update(
        "ctx-a",
        1,
        WatchUpdate::Delta(vec![WatchItem {
            key: "default/pod-a".to_string(),
            action: WatchAction::Deleted,
            item: sample_pod("pod-a", "default"),
        }]),
    ));
    assert_eq!(state.pods.len(), 2);
    assert_eq!(state.key_index.len(), 2);

    let mut updated_c = sample_pod("pod-c", "default");
    updated_c.status = "Succeeded".to_string();
    assert!(state.apply_pod_watch_update(
        "ctx-a",
        1,
        WatchUpdate::Delta(vec![WatchItem {
            key: "default/pod-c".to_string(),
            action: WatchAction::Applied,
            item: updated_c,
        }]),
    ));
    assert_eq!(state.pods.len(), 2);
    let Some(idx_c) = state.key_index.get("default/pod-c") else {
        panic!("pod-c must remain indexed after swap_remove");
    };
    assert_eq!(state.pods[idx_c].status, "Succeeded");
}

#[test]
fn services_state_preserves_endpoints_across_service_and_endpoint_updates() {
    use orbit_core::kubernetes::watchers::WatchItem;

    let mut state = ServicesState::default();
    let _ = state.begin_load_for_cluster("ctx-a");
    state.watch_generation = 1;

    let make_svc = |cluster_ip: &str| ServiceInfo {
        name: "api".to_string(),
        namespace: "prod".to_string(),
        r#type: "ClusterIP".to_string(),
        cluster_ip: cluster_ip.to_string(),
        external_ip: "-".to_string(),
        ports: "80/TCP".to_string(),
        endpoints: "-".to_string(),
        age: "1m".to_string(),
        session_affinity: "None".to_string(),
        internal_traffic_policy: None,
        created: String::new(),
        uid: String::new(),
        selector: Default::default(),
        labels: Default::default(),
        ports_list: Vec::new(),
        endpoints_list: Vec::new(),
        events: Vec::new(),
    };

    assert!(state.apply_watch_update(
        "ctx-a",
        1,
        WatchUpdate::Reset(vec![("prod/api".to_string(), make_svc("10.96.0.1"))]),
    ));
    assert!(state.apply_endpoints_watch_update(
        "ctx-a",
        1,
        WatchUpdate::Delta(vec![WatchItem {
            key: "prod/api".to_string(),
            action: WatchAction::Applied,
            item: ServiceEndpointsSnapshot {
                endpoints: "2 ready".to_string(),
                endpoints_list: vec!["10.0.0.1:80".to_string(), "10.0.0.2:80".to_string()],
            },
        }]),
    ));
    assert_eq!(state.services[0].endpoints, "2 ready");

    assert!(state.apply_watch_update(
        "ctx-a",
        1,
        WatchUpdate::Delta(vec![WatchItem {
            key: "prod/api".to_string(),
            action: WatchAction::Applied,
            item: make_svc("10.96.0.2"),
        }]),
    ));
    assert_eq!(state.services[0].cluster_ip, "10.96.0.2");
    assert_eq!(state.services[0].endpoints, "2 ready");

    assert!(state.apply_endpoints_watch_update(
        "ctx-a",
        1,
        WatchUpdate::Delta(vec![WatchItem {
            key: "prod/api".to_string(),
            action: WatchAction::Deleted,
            item: ServiceEndpointsSnapshot {
                endpoints: "-".to_string(),
                endpoints_list: Vec::new(),
            },
        }]),
    ));
    assert_eq!(state.services[0].endpoints, "-");
    assert!(state.services[0].endpoints_list.is_empty());
}

#[test]
fn events_state_caps_retained_events_under_burst() {
    let mut state = EventsState::default();
    let _ = state.begin_load_for_cluster("ctx-a");
    state.watch_generation = 1;

    let burst: Vec<(String, EventInfo)> = (0..6_000)
        .map(|i| {
            let mut ev = sample_event(&format!("ev-{i}"), "Normal", "Started", "default");
            ev.name = format!("ev-{i}");
            (format!("default/ev-{i}"), ev)
        })
        .collect();

    assert!(state.apply_watch_update("ctx-a", 1, WatchUpdate::Reset(burst)));
    assert_eq!(state.events.len(), MAX_RETAINED_EVENTS);
    assert_eq!(state.key_index.len(), state.events.len());
}

#[test]
fn filtered_rows_cache_reuses_rc_pointer_when_inputs_unchanged_and_invalidates_on_revision() {
    use std::rc::Rc;

    let cache: FilteredRowsCache<String> = FilteredRowsCache::default();
    let key1 = RowCacheKey {
        data_revision: 1,
        namespaces_revision: 1,
        search_query: String::new(),
        extra_filters_hash: 0,
        sort: None,
        aux_filter_tag: 0,
    };
    let first = cache.get_or_compute(key1.clone(), || vec!["a".to_string(), "b".to_string()]);
    let second = cache.get_or_compute(key1.clone(), || panic!("cache hit must not recompute"));
    assert!(Rc::ptr_eq(&first, &second));

    let key2 = RowCacheKey {
        data_revision: 2,
        ..key1
    };
    let third = cache.get_or_compute(key2, || vec!["a".to_string(), "c".to_string()]);
    assert!(!Rc::ptr_eq(&first, &third));
    assert_eq!(third.as_ref(), &vec!["a".to_string(), "c".to_string()]);
}

#[test]
fn filtered_rows_cache_for_table_skips_recompute_on_unchanged_snapshot() {
    use std::rc::Rc;

    use crate::components::data_table::{DataTableState, SortDirection, SortState};

    let cache: FilteredRowsCache<String> = FilteredRowsCache::default();
    let mut table = DataTableState::new();

    let first = cache.get_or_compute_for_table(1, 1, &table, 0, || vec!["row-1".to_string()]);
    assert_eq!(cache.recompute_count(), 1);

    let second =
        cache.get_or_compute_for_table(1, 1, &table, 0, || panic!("cache hit must not recompute"));
    assert!(Rc::ptr_eq(&first, &second));
    assert_eq!(cache.recompute_count(), 1);

    // 1. data_revision change
    let r2 = cache.get_or_compute_for_table(2, 1, &table, 0, || vec!["row-2".to_string()]);
    assert!(!Rc::ptr_eq(&first, &r2));
    assert_eq!(cache.recompute_count(), 2);

    // 2. namespaces_revision change
    let r3 = cache.get_or_compute_for_table(2, 2, &table, 0, || vec!["row-3".to_string()]);
    assert!(!Rc::ptr_eq(&r2, &r3));
    assert_eq!(cache.recompute_count(), 3);

    // 3. search_query change
    table.filters.search_query = "nginx".to_string();
    let r4 = cache.get_or_compute_for_table(2, 2, &table, 0, || vec!["row-4".to_string()]);
    assert!(!Rc::ptr_eq(&r3, &r4));
    assert_eq!(cache.recompute_count(), 4);

    // 4. extra_filters change
    table
        .filters
        .extra_filters
        .insert("status".to_string(), "Running".to_string());
    let r5 = cache.get_or_compute_for_table(2, 2, &table, 0, || vec!["row-5".to_string()]);
    assert!(!Rc::ptr_eq(&r4, &r5));
    assert_eq!(cache.recompute_count(), 5);

    // 5. sort change
    table.sort = Some(SortState {
        column_id: "name".into(),
        direction: SortDirection::Asc,
    });
    let r6 = cache.get_or_compute_for_table(2, 2, &table, 0, || vec!["row-6".to_string()]);
    assert!(!Rc::ptr_eq(&r5, &r6));
    assert_eq!(cache.recompute_count(), 6);

    // 6. aux_filter_tag change
    let r7 = cache.get_or_compute_for_table(2, 2, &table, 42, || vec!["row-7".to_string()]);
    assert!(!Rc::ptr_eq(&r6, &r7));
    assert_eq!(cache.recompute_count(), 7);

    // Unchanged hit after all mutations still skips recomputation
    let r7_hit =
        cache.get_or_compute_for_table(2, 2, &table, 42, || panic!("cache hit must not recompute"));
    assert!(Rc::ptr_eq(&r7, &r7_hit));
    assert_eq!(cache.recompute_count(), 7);
}

#[test]
fn stale_cluster_or_generation_watch_update_is_ignored() {
    let mut state = PodsState::default();
    let _ = state.begin_load_for_cluster("ctx-a");
    state.watch_generation = 2;

    assert!(!state.apply_pod_watch_update(
        "ctx-other",
        2,
        WatchUpdate::Reset(vec![(
            "default/p1".to_string(),
            sample_pod("p1", "default")
        )]),
    ));
    assert!(!state.apply_pod_watch_update(
        "ctx-a",
        1,
        WatchUpdate::Reset(vec![(
            "default/p1".to_string(),
            sample_pod("p1", "default")
        )]),
    ));
    assert!(state.pods.is_empty());
}

#[test]
fn pod_security_apply_loaded_then_prefixed_watch_reset_has_no_duplicates() {
    let mut state = SecurityOverviewState::default();
    let _ = state.begin_load_for_cluster("ctx-a");
    state.watch_generation = 1;

    let make_psa = |ns: &str, mode: &str| PolicyInfo {
        uid: format!("uid-{ns}"),
        name: format!("psa-{ns}"),
        r#type: "Pod Security".to_string(),
        scope: "Namespace".to_string(),
        namespace: ns.to_string(),
        status: "Enforced".to_string(),
        mode: mode.to_string(),
        violations: 0,
        last_updated: "1m".to_string(),
        description: String::new(),
        rules: String::new(),
        kind: "Namespace".to_string(),
    };

    assert!(state.apply_loaded("ctx-a", 1, vec![make_psa("prod", "enforce: baseline")]));
    assert_eq!(state.policies.len(), 1);
    assert_eq!(state.key_index.get("PodSecurity:prod"), Some(0));

    assert!(state.apply_watch_update_prefixed(
        "ctx-a",
        1,
        "PodSecurity",
        WatchUpdate::Reset(vec![(
            "PodSecurity:prod".to_string(),
            make_psa("prod", "enforce: restricted"),
        )]),
    ));
    assert_eq!(state.policies.len(), 1);
    assert_eq!(state.policies[0].mode, "enforce: restricted");
}

#[test]
fn services_state_applies_cached_endpoints_when_endpoints_arrive_before_services() {
    let mut state = ServicesState::default();
    let _ = state.begin_load_for_cluster("ctx-a");
    state.watch_generation = 1;

    // Endpoints arrive BEFORE Services Reset
    let _ = state.apply_endpoints_watch_update(
        "ctx-a",
        1,
        WatchUpdate::Reset(vec![(
            "prod/api".to_string(),
            ServiceEndpointsSnapshot {
                endpoints: "2 ready".to_string(),
                endpoints_list: vec!["10.0.0.1:80".to_string(), "10.0.0.2:80".to_string()],
            },
        )]),
    );

    let svc = ServiceInfo {
        name: "api".to_string(),
        namespace: "prod".to_string(),
        r#type: "ClusterIP".to_string(),
        cluster_ip: "10.96.0.1".to_string(),
        external_ip: "-".to_string(),
        ports: "80/TCP".to_string(),
        endpoints: "-".to_string(),
        age: "1m".to_string(),
        session_affinity: "None".to_string(),
        internal_traffic_policy: None,
        created: String::new(),
        uid: String::new(),
        selector: Default::default(),
        labels: Default::default(),
        ports_list: Vec::new(),
        endpoints_list: Vec::new(),
        events: Vec::new(),
    };
    assert!(state.apply_watch_update(
        "ctx-a",
        1,
        WatchUpdate::Reset(vec![("prod/api".to_string(), svc)]),
    ));
    assert_eq!(state.services.len(), 1);
    assert_eq!(state.services[0].endpoints, "2 ready");
    assert_eq!(state.services[0].endpoints_list.len(), 2);
}

#[test]
fn test_sidebar_badge_count_returns_some_only_when_connected_and_loaded() {
    let mut resources = WorkspaceResourcesState::default();

    for view in WorkspaceView::ALL {
        assert_eq!(
            resources.sidebar_badge_count(view, true),
            None,
            "{view:?} must be None before load"
        );
        assert_eq!(
            resources.sidebar_badge_count(view, false),
            None,
            "{view:?} must be None when disconnected"
        );
    }

    resources.pods.status = PodsLoadStatus::Loaded;
    assert_eq!(
        resources.sidebar_badge_count(WorkspaceView::Pods, true),
        Some(0)
    );
    assert_eq!(
        resources.sidebar_badge_count(WorkspaceView::Pods, false),
        None
    );

    resources.deployments.status = DeploymentsLoadStatus::Loaded;
    resources
        .deployments
        .deployments
        .push(sample_deployment("api", "default"));
    assert_eq!(
        resources.sidebar_badge_count(WorkspaceView::Deployments, true),
        Some(1)
    );
    assert_eq!(
        resources.sidebar_badge_count(WorkspaceView::Deployments, false),
        None
    );

    resources.services.status = ServicesLoadStatus::Loaded;
    resources.nodes.status = NodesLoadStatus::Loaded;
    resources
        .nodes
        .nodes
        .push(sample_node("node-1", "Ready", false));
    resources.events.status = EventsLoadStatus::Loaded;
    resources
        .events
        .events
        .push(sample_event("ev-1", "Normal", "Scheduled", "default"));
    resources.configmaps.status = ConfigMapsLoadStatus::Loaded;
    resources.secrets.status = SecretsLoadStatus::Loaded;
    resources.list_views.hpas.status = HpasLoadStatus::Loaded;
    resources
        .list_views
        .hpas
        .hpas
        .push(sample_hpa("api-hpa", "default"));
    resources.resource_quotas.status = ResourceQuotasLoadStatus::Loaded;
    resources
        .resource_quotas
        .policies
        .push(sample_resource_quota_policy(
            "mem-quota",
            "default",
            "ResourceQuota",
        ));
    assert_eq!(
        resources.sidebar_badge_count(WorkspaceView::Services, true),
        Some(0)
    );
    assert_eq!(
        resources.sidebar_badge_count(WorkspaceView::Nodes, true),
        Some(1)
    );
    assert_eq!(
        resources.sidebar_badge_count(WorkspaceView::Events, true),
        Some(1)
    );
    assert_eq!(
        resources.sidebar_badge_count(WorkspaceView::ConfigMaps, true),
        Some(0)
    );
    assert_eq!(
        resources.sidebar_badge_count(WorkspaceView::Secrets, true),
        Some(0)
    );
    assert_eq!(
        resources.sidebar_badge_count(WorkspaceView::Hpas, true),
        Some(1)
    );
    assert_eq!(
        resources.sidebar_badge_count(WorkspaceView::ResourceQuotas, true),
        Some(1)
    );
    assert_eq!(
        resources.sidebar_badge_count(WorkspaceView::Nodes, false),
        None
    );

    for non_countable in [
        WorkspaceView::Overview,
        WorkspaceView::WorkloadsOverview,
        WorkspaceView::StorageOverview,
        WorkspaceView::SecurityOverview,
    ] {
        assert_eq!(resources.sidebar_badge_count(non_countable, true), None);
    }
}

#[test]
fn test_resource_state_clears_checked_rows_on_cluster_reset_and_prunes_on_reload() {
    let mut deployments = DeploymentsState::new();
    let _ = deployments.begin_load_for_cluster("cluster-a");
    deployments.table.set_row_checked("default/web", true);
    deployments.table.set_row_checked("default/gone", true);

    let generation = deployments.generation;
    assert!(deployments.apply_loaded(
        "cluster-a",
        generation,
        vec![sample_deployment("web", "default")],
    ));
    assert_eq!(deployments.table.checked_row_count(), 1);
    assert!(deployments.table.is_row_checked("default/web"));
    assert!(!deployments.table.is_row_checked("default/gone"));

    // Watch delete also prunes checked row
    let watch_gen = deployments.watch_generation;
    assert!(deployments.apply_watch_update(
        "cluster-a",
        watch_gen,
        WatchUpdate::Delta(vec![orbit_core::kubernetes::watchers::WatchItem {
            action: WatchAction::Deleted,
            key: "default/web".to_string(),
            item: sample_deployment("web", "default"),
        }]),
    ));
    assert_eq!(deployments.table.checked_row_count(), 0);

    // Cluster reset and disconnect clear checked rows across state types
    deployments.table.set_row_checked("default/web", true);
    deployments.reset_for_cluster("cluster-b");
    assert_eq!(deployments.table.checked_row_count(), 0);

    let mut services = ServicesState::new();
    services.table.set_row_checked("default/api", true);
    services.reset_for_cluster("cluster-b");
    assert_eq!(services.table.checked_row_count(), 0);

    let mut events = EventsState::new();
    events.table.set_row_checked("uid-1", true);
    events.reset_for_disconnected();
    assert_eq!(events.table.checked_row_count(), 0);

    let mut quotas = ResourceQuotasState::default();
    quotas
        .table
        .set_row_checked("ResourceQuota/default/q1", true);
    quotas.reset_for_cluster("cluster-b");
    assert_eq!(quotas.table.checked_row_count(), 0);

    let mut ns_view = NamespacesViewState::default();
    ns_view.table.set_row_checked("default", true);
    ns_view.reset_for_cluster();
    assert_eq!(ns_view.table.checked_row_count(), 0);
}

#[test]
fn formatted_pod_rows_cache_reuses_snapshot_and_invalidates_on_change() {
    use std::rc::Rc;

    use crate::components::data_table::{SortDirection, SortState};
    use crate::views::pods::cached_formatted_pod_rows;

    let mut state = PodsState::new();
    let _ = state.begin_load_for_cluster("ctx-a");
    let generation = state.generation;
    let pods: Vec<PodInfo> = (0..1_050)
        .map(|i| {
            let mut p = sample_pod(&format!("pod-{i:04}"), "default");
            p.restarts = i % 5;
            p
        })
        .collect();
    assert!(state.apply_loaded("ctx-a", generation, pods));

    let ns = NamespaceFilterState::default();
    let first = cached_formatted_pod_rows(&state, &ns);
    let second = cached_formatted_pod_rows(&state, &ns);
    assert!(Rc::ptr_eq(&first, &second));
    assert_eq!(state.formatted_row_cache.recompute_count(), 1);
    assert_eq!(first.len(), 1_050);
    assert_eq!(first[0].row_key.as_ref(), "default/pod-0000");
    assert_eq!(first[0].restarts.as_ref(), "0");
    assert_eq!(first[0].cpu.as_ref(), "100m");
    assert_eq!(first[0].memory.as_ref(), "128Mi");

    // Mutate search_query -> invalidates
    state.table.filters.search_query = "pod-0042".to_string();
    let filtered = cached_formatted_pod_rows(&state, &ns);
    assert_eq!(state.formatted_row_cache.recompute_count(), 2);
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].name.as_ref(), "pod-0042");

    // Mutate sort -> invalidates
    state.table.sort = Some(SortState {
        column_id: "restarts".into(),
        direction: SortDirection::Desc,
    });
    let _sorted = cached_formatted_pod_rows(&state, &ns);
    assert_eq!(state.formatted_row_cache.recompute_count(), 3);

    // Mutate data_revision -> invalidates
    state.data_revision = state.data_revision.wrapping_add(1);
    let _rev = cached_formatted_pod_rows(&state, &ns);
    assert_eq!(state.formatted_row_cache.recompute_count(), 4);
}

#[test]
fn formatted_event_rows_cache_reuses_snapshot_and_invalidates_on_change() {
    use std::rc::Rc;

    use crate::components::data_table::{SortDirection, SortState};
    use crate::views::events::cached_formatted_event_rows;

    let mut state = EventsState::new();
    let _ = state.begin_load_for_cluster("ctx-a");
    let generation = state.generation;
    let events: Vec<EventInfo> = (0..1_050)
        .map(|i| {
            let ty = if i % 3 == 0 { "Warning" } else { "Normal" };
            sample_event(&format!("uid-{i:04}"), ty, &format!("Reason{i}"), "default")
        })
        .collect();
    assert!(state.apply_loaded("ctx-a", generation, events));

    let ns = NamespaceFilterState::default();
    let first = cached_formatted_event_rows(&state, &ns);
    let second = cached_formatted_event_rows(&state, &ns);
    assert!(Rc::ptr_eq(&first, &second));
    assert_eq!(state.formatted_row_cache.recompute_count(), 1);
    assert_eq!(first.len(), 1_050);
    assert_eq!(first[0].row_key.as_ref(), "uid-0000");
    assert_eq!(first[0].object_label.as_ref(), "Pod/api-pod");
    assert_eq!(first[0].count.as_ref(), "1");

    // Mutate type_filter -> invalidates
    state.set_type_filter(EventTypeFilter::Warning);
    let warnings = cached_formatted_event_rows(&state, &ns);
    assert_eq!(state.formatted_row_cache.recompute_count(), 2);
    assert_eq!(warnings.len(), 350);

    // Mutate search_query -> invalidates
    state.table.filters.search_query = "Reason0".to_string();
    let _searched = cached_formatted_event_rows(&state, &ns);
    assert_eq!(state.formatted_row_cache.recompute_count(), 3);

    // Mutate sort -> invalidates
    state.table.sort = Some(SortState {
        column_id: "reason".into(),
        direction: SortDirection::Asc,
    });
    let _sorted = cached_formatted_event_rows(&state, &ns);
    assert_eq!(state.formatted_row_cache.recompute_count(), 4);

    // Mutate data_revision -> invalidates
    state.data_revision = state.data_revision.wrapping_add(1);
    let _rev = cached_formatted_event_rows(&state, &ns);
    assert_eq!(state.formatted_row_cache.recompute_count(), 5);
}

#[test]
fn crds_dynamic_resources_and_port_forwards_use_row_cache() {
    use std::collections::BTreeMap;
    use std::rc::Rc;

    use orbit_core::kubernetes::crds::{CrdInfo, CrdScope, DynamicResourceItem};
    use orbit_core::kubernetes::port_forward::PersistedPortForward;

    use crate::views::crds::cached_filtered_crds;
    use crate::views::custom_resources::cached_filtered_dynamic_resources;
    use crate::views::port_forward::cached_filtered_port_forwards;

    let ns = NamespaceFilterState::default();

    // 1. CrdsState
    let mut crds = CrdsState::default();
    let _ = crds.begin_load_for_cluster("ctx-a", false);
    let crd_gen = crds.generation;
    let sample_crd = CrdInfo {
        name: "certificates.cert-manager.io".to_string(),
        group: "cert-manager.io".to_string(),
        kind: "Certificate".to_string(),
        plural: "certificates".to_string(),
        singular: "certificate".to_string(),
        short_names: vec!["cert".to_string()],
        scope: CrdScope::Namespaced,
        preferred_version: "v1".to_string(),
        versions: Vec::new(),
        age: "1d".to_string(),
        created_at: None,
        labels: BTreeMap::new(),
        annotations: BTreeMap::new(),
    };
    let spec = sample_crd.to_dynamic_spec();
    assert!(crds.apply_loaded("ctx-a", crd_gen, vec![sample_crd]));
    let c1 = cached_filtered_crds(&crds);
    let c2 = cached_filtered_crds(&crds);
    assert!(Rc::ptr_eq(&c1, &c2));
    assert_eq!(crds.row_cache.recompute_count(), 1);

    // 2. DynamicResourcesState
    let mut dyn_state = DynamicResourcesState::default();
    let _ = dyn_state.begin_load_for_spec("ctx-a", spec.clone());
    let dyn_gen = dyn_state.generation;
    let dyn_item = DynamicResourceItem {
        uid: "dyn-1".to_string(),
        name: "tls-cert".to_string(),
        namespace: Some("default".to_string()),
        age: "2h".to_string(),
        created_at: None,
        column_values: vec!["True".to_string()],
        labels: BTreeMap::new(),
        annotations: BTreeMap::new(),
    };
    assert!(dyn_state.apply_loaded("ctx-a", dyn_gen, &spec, vec![dyn_item]));
    let d1 = cached_filtered_dynamic_resources(&spec, &dyn_state, &ns);
    let d2 = cached_filtered_dynamic_resources(&spec, &dyn_state, &ns);
    assert!(Rc::ptr_eq(&d1, &d2));
    assert_eq!(dyn_state.row_cache.recompute_count(), 1);

    // 3. PortForwardsState
    let mut pf_state = PortForwardsState::default();
    let _ = pf_state.begin_load_for_cluster("ctx-a");
    let pf_gen = pf_state.generation;
    let pf_item = PersistedPortForward {
        id: "pf-1".to_string(),
        cluster_id: "ctx-a".to_string(),
        kind: "Service".to_string(),
        namespace: "default".to_string(),
        name: "api".to_string(),
        local_port: 8080,
        remote_port: 80,
    };
    assert!(pf_state.apply_loaded("ctx-a", pf_gen, vec![pf_item]));
    let p1 = cached_filtered_port_forwards(&pf_state, &ns);
    let p2 = cached_filtered_port_forwards(&pf_state, &ns);
    assert!(Rc::ptr_eq(&p1, &p2));
    assert_eq!(pf_state.row_cache.recompute_count(), 1);

    // Changing kind_filter or search_query invalidates PortForwardsState cache
    pf_state.set_kind_filter(PortForwardKindFilter::Pod);
    let p3 = cached_filtered_port_forwards(&pf_state, &ns);
    assert_eq!(pf_state.row_cache.recompute_count(), 2);
    assert!(p3.is_empty());
}

#[test]
fn test_all_remaining_resource_states_enable_pagination_and_hydrate_table_preferences() {
    use crate::components::TableColumn;
    use orbit_core::config::{
        PersistedClusterTableFilters, PersistedTableConfig, PersistedTablePreferences,
    };

    let mut prefs = PersistedTablePreferences::default();
    let table_ids = [
        "ingresses",
        "configmaps",
        "secrets",
        "persistent_volumes",
        "persistent_volume_claims",
        "storage_classes",
        "network_policies",
        "pod_security",
        "security_overview",
        "admission_webhooks",
        "namespaces",
        "resource_quotas",
        "crds",
        "port_forwards",
    ];
    for id in table_ids {
        let mut widths = std::collections::HashMap::new();
        widths.insert("name".to_string(), 280);
        prefs.tables.insert(
            id.to_string(),
            PersistedTableConfig {
                column_widths: widths,
                hidden_columns: vec!["age".to_string()],
                page_size: Some(50),
                ..Default::default()
            },
        );
        prefs.clusters.entry("ctx-a".to_string()).or_default().insert(
            id.to_string(),
            PersistedClusterTableFilters {
                search_query: "demo".to_string(),
                ..Default::default()
            },
        );
    }
    let cols = [
        TableColumn::new("name", "Name"),
        TableColumn::new("age", "Age"),
    ];

    macro_rules! check_state {
        ($st:expr, $id:literal) => {{
            let mut st = $st;
            assert!(st.table.pagination.enabled, "{} should enable pagination", $id);
            st.hydrate_table_preferences(Some("ctx-a"), &prefs, &cols);
            assert_eq!(st.table.pagination.page_size, 50, "{}", $id);
            assert_eq!(st.table.column_widths.get("name").copied(), Some(280.0), "{}", $id);
            assert!(st.table.hidden_columns.contains("age"), "{}", $id);
            assert_eq!(st.table.filters.search_query, "demo", "{}", $id);
        }};
    }

    check_state!(IngressesState::default(), "ingresses");
    check_state!(ConfigMapsState::default(), "configmaps");
    check_state!(SecretsState::default(), "secrets");
    check_state!(PersistentVolumesState::default(), "persistent_volumes");
    check_state!(PersistentVolumeClaimsState::default(), "persistent_volume_claims");
    check_state!(StorageClassesState::default(), "storage_classes");
    check_state!(NetworkPoliciesState::default(), "network_policies");
    check_state!(PodSecurityState::default(), "pod_security");
    check_state!(SecurityOverviewState::default(), "security_overview");
    check_state!(AdmissionWebhooksState::default(), "admission_webhooks");
    check_state!(NamespacesViewState::default(), "namespaces");
    check_state!(ResourceQuotasState::default(), "resource_quotas");
    check_state!(CrdsState::default(), "crds");
    check_state!(PortForwardsState::default(), "port_forwards");
}

#[test]
fn test_cluster_switcher_instant_switch_and_individual_disconnect_mru() {
    let mut state = ClusterSwitcherState::new();
    let clusters = vec![
        sample_cluster("ctx-a", Some("Cluster A"), None),
        sample_cluster("ctx-b", Some("Cluster B"), None),
        sample_cluster("ctx-c", Some("Cluster C"), None),
    ];
    state.clusters = clusters.clone();
    state.record_connected_cluster("ctx-a", Some("v1.30.0".to_string()), None);
    state.record_connected_cluster("ctx-b", Some("v1.31.0".to_string()), None);
    state.record_connected_cluster("ctx-c", Some("v1.32.0".to_string()), None);
    state.active_cluster_id = Some("ctx-c".to_string());
    state.connection_state = ClusterConnectionState::Connected {
        cluster_id: "ctx-c".to_string(),
        display_name: "Cluster C".to_string(),
        k8s_version: Some("v1.32.0".to_string()),
    };

    // Instant switch to ctx-a transitions immediately without Connecting state.
    let cmd = state
        .begin_instant_switch("ctx-a")
        .expect("instant switch command");
    assert!(matches!(
        cmd,
        ClusterBridgeCommand::SwitchCluster { ref cluster_id, .. } if cluster_id == "ctx-a"
    ));
    assert_eq!(
        state.connection_state,
        ClusterConnectionState::Connected {
            cluster_id: "ctx-a".to_string(),
            display_name: "Cluster A".to_string(),
            k8s_version: Some("v1.30.0".to_string()),
        }
    );
    assert_eq!(state.connected_cluster_ids_mru(), vec!["ctx-a", "ctx-c", "ctx-b"]);

    // Background disconnect of ctx-b leaves ctx-a active and emits generation 0.
    let (bg_cmd, bg_next) = state
        .begin_disconnect_cluster("ctx-b")
        .expect("background disconnect cmd");
    assert_eq!(
        bg_cmd,
        ClusterBridgeCommand::DisconnectCluster {
            cluster_id: Some("ctx-b".to_string()),
            generation: 0,
        }
    );
    assert!(bg_next.is_none());
    assert_eq!(state.active_cluster_id.as_deref(), Some("ctx-a"));

    // Disconnecting active ctx-a falls back to MRU ctx-c.
    let (_, next_after_a) = state
        .begin_disconnect_cluster("ctx-a")
        .expect("active disconnect cmd");
    assert_eq!(next_after_a.as_deref(), Some("ctx-c"));
    assert_eq!(state.active_cluster_id.as_deref(), Some("ctx-c"));
    assert!(matches!(
        state.connection_state,
        ClusterConnectionState::Connected { ref cluster_id, .. } if cluster_id == "ctx-c"
    ));

    // Disconnecting last connected ctx-c yields Disconnected.
    let (_, next_after_c) = state
        .begin_disconnect_cluster("ctx-c")
        .expect("last disconnect cmd");
    assert!(next_after_c.is_none());
    assert_eq!(state.connection_state, ClusterConnectionState::Disconnected);
}

#[test]
fn test_sidebar_cluster_dropdown_partitions_connected_and_available_clusters() {
    let clusters = vec![
        sample_cluster("prod", Some("Production"), None),
        sample_cluster("staging", Some("Staging"), None),
        sample_cluster("dev", Some("Dev Local"), None),
    ];
    let connected: std::collections::HashSet<&str> = ["prod", "staging"].into_iter().collect();

    let (conn_entries, avail_entries) =
        crate::app::partition_clusters_for_menu(&clusters, Some("prod"), &connected);

    assert_eq!(conn_entries.len(), 2);
    assert!(conn_entries[0].is_active && conn_entries[0].is_connected);
    assert!(!conn_entries[1].is_active && conn_entries[1].is_connected);
    assert_eq!(avail_entries.len(), 1);
    assert_eq!(avail_entries[0].id, "dev");
    assert!(!avail_entries[0].is_connected);
}
