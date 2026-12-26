use super::*;
use crate::state::{LogLineChunk, ResourceWatchPayload, WatchResourceKind, WorkloadActionKind};
use kube::config::Kubeconfig;
use orbit_core::config::OrbitConfig;
use std::collections::HashMap;
use tokio::sync::watch;

fn sample_kubeconfig() -> Kubeconfig {
    let yaml = r#"
apiVersion: v1
kind: Config
clusters:
- name: dev-cluster
  cluster:
    server: http://127.0.0.1:1
- name: prod-cluster
  cluster:
    server: https://10.0.0.10:6443
contexts:
- name: dev-ctx
  context:
    cluster: dev-cluster
    user: dev-user
- name: prod-ctx
  context:
    cluster: prod-cluster
    user: prod-user
users:
- name: dev-user
  user: {}
- name: prod-user
  user: {}
"#;
    Kubeconfig::from_yaml(yaml).expect("valid sample kubeconfig")
}

#[tokio::test]
async fn test_handle_bridge_command_loads_contexts_and_reports_missing_cluster_error() {
    let manager = Arc::new(RwLock::new(KubeManager::new_from_kubeconfig(
        Some(sample_kubeconfig()),
        OrbitConfig::default(),
    )));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(ClusterBridgeCommand::RefreshClusters, &manager, &event_tx).await;
    let loaded_event = event_rx
        .recv()
        .await
        .expect("Expected ContextsLoaded event");
    match loaded_event {
        ClusterBridgeEvent::ContextsLoaded {
            clusters,
            kubeconfig_error,
        } => {
            assert!(kubeconfig_error.is_none());
            let names: Vec<&str> = clusters.iter().map(|c| c.name.as_str()).collect();
            assert_eq!(names, vec!["dev-ctx", "prod-ctx"]);
        }
        other => panic!("Expected ContextsLoaded, got {other:?}"),
    }

    handle_bridge_command(
        ClusterBridgeCommand::SwitchCluster {
            cluster_id: "missing-ctx".to_string(),
            generation: 1,
        },
        &manager,
        &event_tx,
    )
    .await;
    let err_event = event_rx
        .recv()
        .await
        .expect("Expected ConnectionError event");
    match err_event {
        ClusterBridgeEvent::ConnectionError {
            generation,
            cluster_id,
            message,
            ..
        } => {
            assert_eq!(generation, 1);
            assert_eq!(cluster_id.as_deref(), Some("missing-ctx"));
            assert!(
                message.to_lowercase().contains("not found"),
                "Expected 'not found' in error message: {message}"
            );
        }
        other => panic!("Expected ConnectionError, got {other:?}"),
    }
}

#[tokio::test]
async fn test_handle_bridge_command_echoes_switch_and_disconnect_generations() {
    let manager = Arc::new(RwLock::new(KubeManager::new_from_kubeconfig(
        Some(sample_kubeconfig()),
        OrbitConfig::default(),
    )));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let mut tracker = BridgeTaskTracker::default();

    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::SwitchCluster {
            cluster_id: "dev-ctx".to_string(),
            generation: 7,
        },
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;
    match event_rx.recv().await.expect("switch event expected") {
        ClusterBridgeEvent::ClusterConnected { generation, .. }
        | ClusterBridgeEvent::ClusterUnreachable { generation, .. } => {
            assert_eq!(generation, 7);
        }
        other => panic!("expected ClusterConnected or ClusterUnreachable, got {other:?}"),
    }

    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::SwitchCluster {
            cluster_id: "missing-ctx".to_string(),
            generation: 8,
        },
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;
    match event_rx.recv().await.expect("error event expected") {
        ClusterBridgeEvent::ConnectionError { generation, .. } => {
            assert_eq!(generation, 8);
        }
        other => panic!("expected ConnectionError, got {other:?}"),
    }

    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::DisconnectCluster { cluster_id: None, generation: 9 },
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;
    match event_rx.recv().await.expect("disconnect event expected") {
        ClusterBridgeEvent::ClusterDisconnected { generation, .. } => {
            assert_eq!(generation, 9);
        }
        other => panic!("expected ClusterDisconnected, got {other:?}"),
    }

    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::ReconnectActiveCluster { generation: 10 },
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;
    match event_rx.recv().await.expect("reconnect event expected") {
        ClusterBridgeEvent::ClusterConnected { generation, .. }
        | ClusterBridgeEvent::ClusterUnreachable { generation, .. }
        | ClusterBridgeEvent::ConnectionError { generation, .. } => {
            assert_eq!(generation, 10);
        }
        other => panic!("expected reconnect transition event, got {other:?}"),
    }
}

#[tokio::test]
async fn test_handle_bridge_command_load_overview_without_active_client_emits_failure() {
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(
        ClusterBridgeCommand::LoadOverview {
            cluster_id: "missing-ctx".to_string(),
            generation: 7,
        },
        &manager,
        &event_tx,
    )
    .await;

    let event = event_rx
        .recv()
        .await
        .expect("Expected OverviewLoadFailed event");
    match event {
        ClusterBridgeEvent::OverviewLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            assert_eq!(cluster_id, "missing-ctx");
            assert_eq!(generation, 7);
            assert!(!message.trim().is_empty());
        }
        other => panic!("Expected OverviewLoadFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn test_handle_bridge_command_load_overview_telemetry_without_active_client_emits_failure() {
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(
        ClusterBridgeCommand::LoadOverviewTelemetry {
            cluster_id: "missing-ctx".to_string(),
            generation: 9,
        },
        &manager,
        &event_tx,
    )
    .await;

    let event = event_rx
        .recv()
        .await
        .expect("Expected OverviewTelemetryLoadFailed event");
    match event {
        ClusterBridgeEvent::OverviewTelemetryLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            assert_eq!(cluster_id, "missing-ctx");
            assert_eq!(generation, 9);
            assert!(!message.trim().is_empty());
        }
        other => panic!("Expected OverviewTelemetryLoadFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn test_handle_bridge_command_load_namespaces_without_active_client_emits_failure() {
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(
        ClusterBridgeCommand::LoadNamespaces {
            cluster_id: "missing-ctx".to_string(),
            generation: 5,
        },
        &manager,
        &event_tx,
    )
    .await;

    let event = event_rx
        .recv()
        .await
        .expect("Expected NamespacesLoadFailed event");
    match event {
        ClusterBridgeEvent::NamespacesLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            assert_eq!(cluster_id, "missing-ctx");
            assert_eq!(generation, 5);
            assert!(!message.trim().is_empty());
        }
        other => panic!("Expected NamespacesLoadFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn test_handle_bridge_command_save_namespace_selection_persists_to_config() {
    let _guard = orbit_core::config::TestConfigDirGuard::new("gpui_ns_bridge");
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::load())));
    let (event_tx, _event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(
        ClusterBridgeCommand::SaveNamespaceSelection {
            cluster_id: "ctx-a".to_string(),
            view_id: "workloads-pods".to_string(),
            namespaces: vec!["payments".to_string()],
        },
        &manager,
        &event_tx,
    )
    .await;

    let reloaded = OrbitConfig::load();
    assert_eq!(
        reloaded.selected_namespaces_for_cluster_view("ctx-a", "workloads-pods"),
        vec!["payments".to_string()]
    );
}

#[tokio::test]
async fn test_handle_bridge_command_save_workspace_tabs_persists_to_config() {
    let _guard = orbit_core::config::TestConfigDirGuard::new("gpui_tabs_bridge");
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::load())));
    let (event_tx, _event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(
        ClusterBridgeCommand::SaveWorkspaceTabs {
            cluster_id: "ctx-a".to_string(),
            open_tabs: vec![
                "core-overview".to_string(),
                "workloads-deployments".to_string(),
            ],
            active_tab: Some("workloads-deployments".to_string()),
        },
        &manager,
        &event_tx,
    )
    .await;

    let reloaded = OrbitConfig::load();
    assert_eq!(
        reloaded.workspace_tabs_for_cluster("ctx-a"),
        Some(orbit_core::config::PersistedClusterTabs {
            open_tabs: vec![
                "core-overview".to_string(),
                "workloads-deployments".to_string(),
            ],
            active_tab: Some("workloads-deployments".to_string()),
        })
    );
}

#[tokio::test]
async fn test_bridge_save_table_config_and_cluster_filters_persists_to_orbit_config() {
    use orbit_core::config::{
        PersistedClusterTableFilters, PersistedSortDirection, PersistedTableConfig,
    };
    use std::collections::HashMap;

    let _guard = orbit_core::config::TestConfigDirGuard::new("gpui_table_prefs_bridge");
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::load())));
    let (event_tx, _event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(
        ClusterBridgeCommand::SaveTableConfig {
            table_id: "pods".to_string(),
            config: PersistedTableConfig {
                page_size: Some(50),
                hidden_columns: vec!["node".to_string()],
                sort_column: Some("name".to_string()),
                sort_direction: Some(PersistedSortDirection::Asc),
                ..Default::default()
            },
        },
        &manager,
        &event_tx,
    )
    .await;

    let mut extra = HashMap::new();
    extra.insert("status".to_string(), "Running".to_string());
    handle_bridge_command(
        ClusterBridgeCommand::SaveClusterTableFilters {
            cluster_id: "ctx-a".to_string(),
            table_id: "pods".to_string(),
            filters: PersistedClusterTableFilters {
                search_query: "nginx".to_string(),
                extra_filters: extra,
            },
        },
        &manager,
        &event_tx,
    )
    .await;

    let reloaded = OrbitConfig::load();
    let prefs = reloaded.table_preferences();
    assert_eq!(prefs.tables.get("pods").and_then(|c| c.page_size), Some(50));
    assert_eq!(
        prefs
            .clusters
            .get("ctx-a")
            .and_then(|m| m.get("pods"))
            .map(|f| f.search_query.as_str()),
        Some("nginx")
    );
}

#[tokio::test]
async fn test_handle_bridge_command_load_deployments_without_client_emits_failure() {
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(
        ClusterBridgeCommand::LoadDeployments {
            cluster_id: "missing-ctx".to_string(),
            generation: 9,
        },
        &manager,
        &event_tx,
    )
    .await;

    let event = event_rx
        .recv()
        .await
        .expect("Expected DeploymentsLoadFailed event");
    match event {
        ClusterBridgeEvent::DeploymentsLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            assert_eq!(cluster_id, "missing-ctx");
            assert_eq!(generation, 9);
            assert!(!message.trim().is_empty());
        }
        other => panic!("Expected DeploymentsLoadFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn test_handle_bridge_command_load_statefulsets_without_client_emits_failure() {
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(
        ClusterBridgeCommand::LoadStatefulSets {
            cluster_id: "missing-ctx".to_string(),
            generation: 9,
        },
        &manager,
        &event_tx,
    )
    .await;

    let event = event_rx
        .recv()
        .await
        .expect("Expected StatefulSetsLoadFailed event");
    match event {
        ClusterBridgeEvent::StatefulSetsLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            assert_eq!(cluster_id, "missing-ctx");
            assert_eq!(generation, 9);
            assert!(!message.trim().is_empty());
        }
        other => panic!("Expected StatefulSetsLoadFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn test_handle_bridge_command_load_replicasets_without_client_emits_failure() {
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(
        ClusterBridgeCommand::LoadReplicaSets {
            cluster_id: "missing-ctx".to_string(),
            generation: 9,
        },
        &manager,
        &event_tx,
    )
    .await;

    let event = event_rx
        .recv()
        .await
        .expect("Expected ReplicaSetsLoadFailed event");
    match event {
        ClusterBridgeEvent::ReplicaSetsLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            assert_eq!(cluster_id, "missing-ctx");
            assert_eq!(generation, 9);
            assert!(!message.trim().is_empty());
        }
        other => panic!("Expected ReplicaSetsLoadFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn test_handle_bridge_command_load_daemonsets_without_client_emits_failure() {
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(
        ClusterBridgeCommand::LoadDaemonSets {
            cluster_id: "missing-ctx".to_string(),
            generation: 11,
        },
        &manager,
        &event_tx,
    )
    .await;

    let event = event_rx
        .recv()
        .await
        .expect("Expected DaemonSetsLoadFailed event");
    match event {
        ClusterBridgeEvent::DaemonSetsLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            assert_eq!(cluster_id, "missing-ctx");
            assert_eq!(generation, 11);
            assert!(!message.trim().is_empty());
        }
        other => panic!("Expected DaemonSetsLoadFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn test_handle_bridge_command_load_pods_without_client_emits_failure() {
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(
        ClusterBridgeCommand::LoadPods {
            cluster_id: "missing-ctx".to_string(),
            generation: 11,
        },
        &manager,
        &event_tx,
    )
    .await;

    let event = event_rx
        .recv()
        .await
        .expect("Expected PodsLoadFailed event");
    match event {
        ClusterBridgeEvent::PodsLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            assert_eq!(cluster_id, "missing-ctx");
            assert_eq!(generation, 11);
            assert!(!message.trim().is_empty());
        }
        other => panic!("Expected PodsLoadFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn test_handle_bridge_command_load_nodes_without_client_emits_failure() {
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(
        ClusterBridgeCommand::LoadNodes {
            cluster_id: "missing-ctx".to_string(),
            generation: 7,
        },
        &manager,
        &event_tx,
    )
    .await;

    let event = event_rx
        .recv()
        .await
        .expect("Expected NodesLoadFailed event");
    match event {
        ClusterBridgeEvent::NodesLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            assert_eq!(cluster_id, "missing-ctx");
            assert_eq!(generation, 7);
            assert!(!message.trim().is_empty());
        }
        other => panic!("Expected NodesLoadFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn test_handle_bridge_command_load_resource_yaml_without_client_emits_failure() {
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(
        ClusterBridgeCommand::LoadResourceYaml {
            cluster_id: "missing-ctx".to_string(),
            generation: 4,
            kind: "Deployment".to_string(),
            namespace: Some("default".to_string()),
            name: "web".to_string(),
        },
        &manager,
        &event_tx,
    )
    .await;

    let event = event_rx
        .recv()
        .await
        .expect("Expected ResourceYamlLoadFailed event");
    match event {
        ClusterBridgeEvent::ResourceYamlLoadFailed {
            cluster_id,
            generation,
            kind,
            namespace,
            name,
            message,
        } => {
            assert_eq!(cluster_id, "missing-ctx");
            assert_eq!(generation, 4);
            assert_eq!(kind, "Deployment");
            assert_eq!(namespace.as_deref(), Some("default"));
            assert_eq!(name, "web");
            assert!(!message.trim().is_empty());
        }
        other => panic!("Expected ResourceYamlLoadFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn test_handle_bridge_command_load_resource_for_edit_without_client_emits_failure() {
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(
        ClusterBridgeCommand::LoadResourceForEdit {
            cluster_id: "missing-ctx".to_string(),
            request_id: 7,
            kind: "ConfigMap".to_string(),
            namespace: Some("default".to_string()),
            name: "app-cfg".to_string(),
        },
        &manager,
        &event_tx,
    )
    .await;

    let event = event_rx
        .recv()
        .await
        .expect("Expected ResourceForEditLoadFailed event");
    match event {
        ClusterBridgeEvent::ResourceForEditLoadFailed {
            cluster_id,
            request_id,
            kind,
            namespace,
            name,
            message,
        } => {
            assert_eq!(cluster_id, "missing-ctx");
            assert_eq!(request_id, 7);
            assert_eq!(kind, "ConfigMap");
            assert_eq!(namespace.as_deref(), Some("default"));
            assert_eq!(name, "app-cfg");
            assert!(message.contains("missing-ctx"));
        }
        other => panic!("Expected ResourceForEditLoadFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn test_handle_bridge_command_apply_resource_without_client_emits_failure() {
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(
        ClusterBridgeCommand::ApplyResource {
            cluster_id: "missing-ctx".to_string(),
            request_id: 11,
            kind: "ConfigMap".to_string(),
            namespace: Some("default".to_string()),
            name: "app-cfg".to_string(),
            raw_json: serde_json::json!({ "apiVersion": "v1", "kind": "ConfigMap" }),
        },
        &manager,
        &event_tx,
    )
    .await;

    let event = event_rx
        .recv()
        .await
        .expect("Expected ResourceApplyFailed event");
    match event {
        ClusterBridgeEvent::ResourceApplyFailed {
            cluster_id,
            request_id,
            kind,
            namespace,
            name,
            message,
            is_conflict,
        } => {
            assert_eq!(cluster_id, "missing-ctx");
            assert_eq!(request_id, 11);
            assert_eq!(kind, "ConfigMap");
            assert_eq!(namespace.as_deref(), Some("default"));
            assert_eq!(name, "app-cfg");
            assert!(message.contains("missing-ctx"));
            assert!(!is_conflict);
        }
        other => panic!("Expected ResourceApplyFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn test_handle_bridge_command_dry_run_without_client_emits_failure() {
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(
        ClusterBridgeCommand::DryRunApplyResource {
            cluster_id: "missing-ctx".to_string(),
            request_id: 21,
            kind: "ConfigMap".to_string(),
            namespace: Some("default".to_string()),
            name: "app-cfg".to_string(),
            raw_json: serde_json::json!({ "apiVersion": "v1", "kind": "ConfigMap" }),
        },
        &manager,
        &event_tx,
    )
    .await;

    match event_rx.recv().await.expect("DryRunPreviewFailed") {
        ClusterBridgeEvent::DryRunPreviewFailed {
            cluster_id,
            request_id,
            kind,
            namespace,
            name,
            message,
            is_conflict,
        } => {
            assert_eq!(cluster_id, "missing-ctx");
            assert_eq!(request_id, 21);
            assert_eq!(kind, "ConfigMap");
            assert_eq!(namespace.as_deref(), Some("default"));
            assert_eq!(name, "app-cfg");
            assert!(message.contains("missing-ctx"));
            assert!(!is_conflict);
        }
        other => panic!("Expected DryRunPreviewFailed, got {other:?}"),
    }

    handle_bridge_command(
        ClusterBridgeCommand::DryRunCreateResource {
            cluster_id: "missing-ctx".to_string(),
            request_id: 22,
            kind: "ConfigMap".to_string(),
            namespace: Some("default".to_string()),
            raw_json: serde_json::json!({
                "apiVersion": "v1",
                "kind": "ConfigMap",
                "metadata": { "name": "new-cfg" }
            }),
        },
        &manager,
        &event_tx,
    )
    .await;

    match event_rx.recv().await.expect("DryRunPreviewFailed") {
        ClusterBridgeEvent::DryRunPreviewFailed {
            request_id,
            name,
            is_conflict,
            ..
        } => {
            assert_eq!(request_id, 22);
            assert_eq!(name, "new-cfg");
            assert!(!is_conflict);
        }
        other => panic!("Expected DryRunPreviewFailed, got {other:?}"),
    }

    let spec = orbit_core::kubernetes::crds::DynamicResourceSpec {
        crd_name: "widgets.example.io".to_string(),
        group: "example.io".to_string(),
        version: "v1".to_string(),
        kind: "Widget".to_string(),
        plural: "widgets".to_string(),
        scope: orbit_core::kubernetes::crds::CrdScope::Namespaced,
    };
    handle_bridge_command(
        ClusterBridgeCommand::DryRunApplyDynamicResource {
            cluster_id: "missing-ctx".to_string(),
            request_id: 23,
            spec,
            namespace: Some("default".to_string()),
            name: "w-1".to_string(),
            raw_json: serde_json::json!({}),
        },
        &manager,
        &event_tx,
    )
    .await;

    match event_rx.recv().await.expect("DryRunPreviewFailed") {
        ClusterBridgeEvent::DryRunPreviewFailed {
            request_id,
            kind,
            name,
            is_conflict,
            ..
        } => {
            assert_eq!(request_id, 23);
            assert_eq!(kind, "Widget");
            assert_eq!(name, "w-1");
            assert!(!is_conflict);
        }
        other => panic!("Expected DryRunPreviewFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn test_handle_bridge_command_load_services_without_client_emits_failure() {
    let manager = Arc::new(RwLock::new(KubeManager::new().await));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(
        ClusterBridgeCommand::LoadServices {
            cluster_id: "missing-ctx".to_string(),
            generation: 3,
        },
        &manager,
        &event_tx,
    )
    .await;

    let event = event_rx
        .recv()
        .await
        .expect("Expected ServicesLoadFailed event");
    match event {
        ClusterBridgeEvent::ServicesLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            assert_eq!(cluster_id, "missing-ctx");
            assert_eq!(generation, 3);
            assert!(!message.trim().is_empty());
        }
        other => panic!("Expected ServicesLoadFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn test_handle_bridge_command_persists_appearance_and_experience_settings() {
    let _guard = orbit_core::config::TestConfigDirGuard::new("bridge_settings_persist");
    let mut seeded = OrbitConfig::default();
    seeded.update_ui_style("glass");
    seeded.update_accent_color("violet");
    seeded.save().expect("seed legacy config");

    let manager = Arc::new(RwLock::new(KubeManager::new_empty(seeded)));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(
        ClusterBridgeCommand::SaveThemeMode {
            mode: "light".to_string(),
        },
        &manager,
        &event_tx,
    )
    .await;
    handle_bridge_command(
        ClusterBridgeCommand::SaveAutoCheckUpdates { enabled: false },
        &manager,
        &event_tx,
    )
    .await;

    assert!(matches!(
        event_rx.try_recv(),
        Ok(ClusterBridgeEvent::SettingsSaved {
            target: crate::state::SettingsSaveTarget::ThemeMode,
        })
    ));
    assert!(matches!(
        event_rx.try_recv(),
        Ok(ClusterBridgeEvent::SettingsSaved {
            target: crate::state::SettingsSaveTarget::AutoCheckUpdates,
        })
    ));
    assert!(event_rx.try_recv().is_err());

    let loaded = OrbitConfig::load();
    assert_eq!(loaded.theme_mode(), "light");
    assert!(!loaded.auto_check_updates());
    assert_eq!(loaded.ui_style(), "glass");
    assert_eq!(loaded.accent_color(), "violet");

    handle_bridge_command(
        ClusterBridgeCommand::SaveThemeMode {
            mode: "dark".to_string(),
        },
        &manager,
        &event_tx,
    )
    .await;

    assert!(matches!(
        event_rx.try_recv(),
        Ok(ClusterBridgeEvent::SettingsSaved {
            target: crate::state::SettingsSaveTarget::ThemeMode,
        })
    ));
    assert!(event_rx.try_recv().is_err());

    let after_reset = OrbitConfig::load();
    assert_eq!(after_reset.theme_mode(), "dark");
    assert!(!after_reset.values.contains_key("themeMode"));
    assert_eq!(after_reset.ui_style(), "glass");
    assert_eq!(after_reset.accent_color(), "violet");
    assert!(!after_reset.auto_check_updates());
}

#[tokio::test]
async fn test_handle_bridge_command_load_workloads_overview_without_active_client_emits_failure() {
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(
        ClusterBridgeCommand::LoadWorkloadsOverview {
            cluster_id: "missing-ctx".to_string(),
            generation: 3,
        },
        &manager,
        &event_tx,
    )
    .await;

    let event = event_rx
        .recv()
        .await
        .expect("Expected WorkloadsOverviewLoadFailed event");
    match event {
        ClusterBridgeEvent::WorkloadsOverviewLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            assert_eq!(cluster_id, "missing-ctx");
            assert_eq!(generation, 3);
            assert!(!message.trim().is_empty());
        }
        other => panic!("Expected WorkloadsOverviewLoadFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn test_handle_bridge_command_load_jobs_without_client_emits_failure() {
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(
        ClusterBridgeCommand::LoadJobs {
            cluster_id: "missing-ctx".to_string(),
            generation: 13,
        },
        &manager,
        &event_tx,
    )
    .await;

    let event = event_rx
        .recv()
        .await
        .expect("Expected JobsLoadFailed event");
    match event {
        ClusterBridgeEvent::JobsLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            assert_eq!(cluster_id, "missing-ctx");
            assert_eq!(generation, 13);
            assert!(!message.trim().is_empty());
        }
        other => panic!("Expected JobsLoadFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn test_handle_bridge_command_load_cronjobs_without_client_emits_failure() {
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(
        ClusterBridgeCommand::LoadCronJobs {
            cluster_id: "missing-ctx".to_string(),
            generation: 14,
        },
        &manager,
        &event_tx,
    )
    .await;

    let event = event_rx
        .recv()
        .await
        .expect("Expected CronJobsLoadFailed event");
    match event {
        ClusterBridgeEvent::CronJobsLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            assert_eq!(cluster_id, "missing-ctx");
            assert_eq!(generation, 14);
            assert!(!message.trim().is_empty());
        }
        other => panic!("Expected CronJobsLoadFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn test_handle_bridge_command_load_ingresses_without_client_emits_failure() {
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(
        ClusterBridgeCommand::LoadIngresses {
            cluster_id: "missing-ctx".to_string(),
            generation: 15,
        },
        &manager,
        &event_tx,
    )
    .await;

    let event = event_rx
        .recv()
        .await
        .expect("Expected IngressesLoadFailed event");
    match event {
        ClusterBridgeEvent::IngressesLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            assert_eq!(cluster_id, "missing-ctx");
            assert_eq!(generation, 15);
            assert!(!message.trim().is_empty());
        }
        other => panic!("Expected IngressesLoadFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn test_handle_bridge_command_load_persistent_volumes_without_client_emits_failure() {
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(
        ClusterBridgeCommand::LoadPersistentVolumes {
            cluster_id: "missing-ctx".to_string(),
            generation: 16,
        },
        &manager,
        &event_tx,
    )
    .await;

    let event = event_rx
        .recv()
        .await
        .expect("Expected PersistentVolumesLoadFailed event");
    match event {
        ClusterBridgeEvent::PersistentVolumesLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            assert_eq!(cluster_id, "missing-ctx");
            assert_eq!(generation, 16);
            assert!(!message.trim().is_empty());
        }
        other => panic!("Expected PersistentVolumesLoadFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn test_handle_bridge_command_load_persistent_volume_claims_without_client_emits_failure() {
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(
        ClusterBridgeCommand::LoadPersistentVolumeClaims {
            cluster_id: "missing-ctx".to_string(),
            generation: 17,
        },
        &manager,
        &event_tx,
    )
    .await;

    let event = event_rx
        .recv()
        .await
        .expect("Expected PersistentVolumeClaimsLoadFailed event");
    match event {
        ClusterBridgeEvent::PersistentVolumeClaimsLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            assert_eq!(cluster_id, "missing-ctx");
            assert_eq!(generation, 17);
            assert!(!message.trim().is_empty());
        }
        other => panic!("Expected PersistentVolumeClaimsLoadFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn test_handle_bridge_command_load_network_policies_without_client_emits_failure() {
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(
        ClusterBridgeCommand::LoadNetworkPolicies {
            cluster_id: "missing-ctx".to_string(),
            generation: 19,
        },
        &manager,
        &event_tx,
    )
    .await;

    let Some(event) = event_rx.recv().await else {
        panic!("Expected NetworkPoliciesLoadFailed event");
    };
    match event {
        ClusterBridgeEvent::NetworkPoliciesLoadFailed {
            cluster_id,
            generation,
            message,
        } => {
            assert_eq!(cluster_id, "missing-ctx");
            assert_eq!(generation, 19);
            assert!(!message.trim().is_empty());
        }
        other => panic!("Expected NetworkPoliciesLoadFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn test_handle_bridge_command_emits_load_failed_when_no_active_client_for_new_views() {
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(
        ClusterBridgeCommand::LoadPodSecurity {
            cluster_id: "missing-ctx".to_string(),
            generation: 20,
        },
        &manager,
        &event_tx,
    )
    .await;
    match event_rx.recv().await {
        Some(ClusterBridgeEvent::PodSecurityLoadFailed {
            cluster_id,
            generation,
            message,
        }) => {
            assert_eq!(cluster_id, "missing-ctx");
            assert_eq!(generation, 20);
            assert!(!message.trim().is_empty());
        }
        other => panic!("Expected PodSecurityLoadFailed, got {other:?}"),
    }

    handle_bridge_command(
        ClusterBridgeCommand::LoadResourceQuotas {
            cluster_id: "missing-ctx".to_string(),
            generation: 21,
        },
        &manager,
        &event_tx,
    )
    .await;
    match event_rx.recv().await {
        Some(ClusterBridgeEvent::ResourceQuotasLoadFailed {
            cluster_id,
            generation,
            message,
        }) => {
            assert_eq!(cluster_id, "missing-ctx");
            assert_eq!(generation, 21);
            assert!(!message.trim().is_empty());
        }
        other => panic!("Expected ResourceQuotasLoadFailed, got {other:?}"),
    }

    handle_bridge_command(
        ClusterBridgeCommand::LoadStorageOverview {
            cluster_id: "missing-ctx".to_string(),
            generation: 22,
        },
        &manager,
        &event_tx,
    )
    .await;
    match event_rx.recv().await {
        Some(ClusterBridgeEvent::StorageOverviewLoadFailed {
            cluster_id,
            generation,
            message,
        }) => {
            assert_eq!(cluster_id, "missing-ctx");
            assert_eq!(generation, 22);
            assert!(!message.trim().is_empty());
        }
        other => panic!("Expected StorageOverviewLoadFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn test_load_hpas_storage_classes_security_webhooks_without_client_emit_failed() {
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let cases = [
        (
            ClusterBridgeCommand::LoadHpas {
                cluster_id: "missing-ctx".to_string(),
                generation: 30,
            },
            "HpasLoadFailed",
        ),
        (
            ClusterBridgeCommand::LoadStorageClasses {
                cluster_id: "missing-ctx".to_string(),
                generation: 30,
            },
            "StorageClassesLoadFailed",
        ),
        (
            ClusterBridgeCommand::LoadSecurityOverview {
                cluster_id: "missing-ctx".to_string(),
                generation: 30,
            },
            "SecurityOverviewLoadFailed",
        ),
        (
            ClusterBridgeCommand::LoadAdmissionWebhooks {
                cluster_id: "missing-ctx".to_string(),
                generation: 30,
            },
            "AdmissionWebhooksLoadFailed",
        ),
    ];
    for (command, expected) in cases {
        handle_bridge_command(command, &manager, &event_tx).await;
        let event = event_rx.recv().await;
        let rendered = format!("{event:?}");
        assert!(
            rendered.contains(expected),
            "expected {expected}, got {rendered}"
        );
        assert!(rendered.contains("missing-ctx"));
    }
}

#[tokio::test]
async fn test_handle_bridge_command_add_cluster_emits_cluster_added_and_failed_events() {
    let _guard = orbit_core::config::TestConfigDirGuard::new("gpui_bridge_add_cluster");
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::load())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    let valid_yaml = r#"
apiVersion: v1
kind: Config
clusters:
  - name: bridge-cl
    cluster:
      server: https://10.0.0.50:6443
contexts:
  - name: bridge-ctx
    context:
      cluster: bridge-cl
      user: bridge-u
users:
  - name: bridge-u
    user:
      token: tok
"#;

    let req = orbit_core::kubernetes::kubeconfig_import::AddClusterRequest {
        source: orbit_core::kubernetes::kubeconfig_import::AddClusterSource::YamlContent(
            valid_yaml.to_string(),
        ),
        selected_contexts: vec!["bridge-ctx".to_string()],
        customization: None,
        switch_context: false,
    };

    handle_bridge_command(
        ClusterBridgeCommand::AddCluster(req.clone()),
        &manager,
        &event_tx,
    )
    .await;

    let ev1 = event_rx.recv().await.expect("ClusterAdded event expected");
    match ev1 {
        ClusterBridgeEvent::ClusterAdded {
            added_contexts,
            clusters,
            switch_outcome,
            ..
        } => {
            assert_eq!(added_contexts, vec!["bridge-ctx".to_string()]);
            assert_eq!(clusters.len(), 1);
            assert!(switch_outcome.is_none());
        }
        other => panic!("expected ClusterAdded, got {other:?}"),
    }

    // Duplicate context should emit AddClusterFailed
    handle_bridge_command(ClusterBridgeCommand::AddCluster(req), &manager, &event_tx).await;
    let ev2 = event_rx
        .recv()
        .await
        .expect("AddClusterFailed event expected");
    match ev2 {
        ClusterBridgeEvent::AddClusterFailed { message } => {
            assert!(message.contains("already exists"), "got: {message}");
        }
        other => panic!("expected AddClusterFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn test_handle_bridge_command_load_cluster_edit_details_returns_loaded_or_failed() {
    let _guard = orbit_core::config::TestConfigDirGuard::new("bridge_load_edit_details");
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(
        orbit_core::config::OrbitConfig::load(),
    )));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    let yaml = r#"
apiVersion: v1
kind: Config
clusters:
  - name: det-cl
    cluster:
      server: https://10.0.5.1:6443
contexts:
  - name: det-ctx
    context:
      cluster: det-cl
      user: det-u
users:
  - name: det-u
    user:
      token: det-tok
"#;
    {
        let mut guard = manager.write().await;
        guard
            .add_kubeconfig_content_without_switch(yaml)
            .expect("add managed kubeconfig");
    }

    handle_bridge_command(
        ClusterBridgeCommand::LoadClusterEditDetails {
            cluster_id: "det-ctx".to_string(),
        },
        &manager,
        &event_tx,
    )
    .await;

    match event_rx.recv().await.expect("details loaded") {
        ClusterBridgeEvent::ClusterEditDetailsLoaded { details } => {
            assert_eq!(details.cluster_id, "det-ctx");
            assert_eq!(
                details.server_url.as_deref(),
                Some("https://10.0.5.1:6443")
            );
            assert!(details.has_token);
            assert!(matches!(
                details.source,
                orbit_core::kubernetes::kubeconfig_import::ClusterConfigSource::OrbitManaged { .. }
            ));
        }
        other => panic!("expected ClusterEditDetailsLoaded, got {other:?}"),
    }

    handle_bridge_command(
        ClusterBridgeCommand::LoadClusterEditDetails {
            cluster_id: "missing-ctx".to_string(),
        },
        &manager,
        &event_tx,
    )
    .await;

    match event_rx.recv().await.expect("details failed") {
        ClusterBridgeEvent::ClusterEditDetailsFailed {
            cluster_id,
            message,
        } => {
            assert_eq!(cluster_id, "missing-ctx");
            assert!(message.contains("not found"), "got: {message}");
        }
        other => panic!("expected ClusterEditDetailsFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn test_handle_bridge_command_update_cluster_persists_metadata_and_token() {
    let _guard = orbit_core::config::TestConfigDirGuard::new("bridge_update_cluster");
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(
        orbit_core::config::OrbitConfig::load(),
    )));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    let yaml = r#"
apiVersion: v1
kind: Config
clusters:
  - name: upd-cl
    cluster:
      server: https://10.0.6.1:6443
contexts:
  - name: upd-ctx
    context:
      cluster: upd-cl
      user: upd-u
users:
  - name: upd-u
    user:
      token: old-tok
"#;
    let file_path = {
        let mut guard = manager.write().await;
        guard
            .add_kubeconfig_content_without_switch(yaml)
            .expect("add managed kubeconfig")
    };

    handle_bridge_command(
        ClusterBridgeCommand::UpdateCluster(
            orbit_core::kubernetes::kubeconfig_import::UpdateClusterRequest {
                cluster_id: "upd-ctx".to_string(),
                customization: orbit_core::kubernetes::models::ClusterCustomization {
                    alias: Some("Updated Alias".to_string()),
                    tags: vec!["prod".to_string()],
                    color: Some("#3b82f6".to_string()),
                    description: Some("Updated desc".to_string()),
                    safe_mode: true,
                },
                connection_patch: Some(
                    orbit_core::kubernetes::kubeconfig_import::ClusterConnectionPatch {
                        server_url: Some("https://10.0.6.2:6443".to_string()),
                        auth_type: Some(
                            orbit_core::kubernetes::kubeconfig_import::ManualAuthType::Token,
                        ),
                        token: Some("new-secret-tok".to_string()),
                        ..Default::default()
                    },
                ),
            },
        ),
        &manager,
        &event_tx,
    )
    .await;

    match event_rx.recv().await.expect("cluster updated") {
        ClusterBridgeEvent::ClusterUpdated(outcome) => {
            assert_eq!(outcome.cluster_id, "upd-ctx");
            assert!(!outcome.reconnected);
            let cluster = outcome
                .clusters
                .iter()
                .find(|c| c.id == "upd-ctx")
                .expect("upd-ctx in clusters");
            assert_eq!(cluster.alias.as_deref(), Some("Updated Alias"));
            assert_eq!(cluster.server_url.as_deref(), Some("https://10.0.6.2:6443"));
            assert!(cluster.safe_mode);
        }
        other => panic!("expected ClusterUpdated, got {other:?}"),
    }

    let on_disk = std::fs::read_to_string(&file_path).unwrap();
    assert!(on_disk.contains("new-secret-tok"));

    // Invalid URL returns ClusterUpdateFailed
    handle_bridge_command(
        ClusterBridgeCommand::UpdateCluster(
            orbit_core::kubernetes::kubeconfig_import::UpdateClusterRequest {
                cluster_id: "upd-ctx".to_string(),
                customization: orbit_core::kubernetes::models::ClusterCustomization::default(),
                connection_patch: Some(
                    orbit_core::kubernetes::kubeconfig_import::ClusterConnectionPatch {
                        server_url: Some("ftp://invalid".to_string()),
                        ..Default::default()
                    },
                ),
            },
        ),
        &manager,
        &event_tx,
    )
    .await;

    match event_rx.recv().await.expect("update failed") {
        ClusterBridgeEvent::ClusterUpdateFailed {
            cluster_id,
            message,
        } => {
            assert_eq!(cluster_id, "upd-ctx");
            assert!(!message.is_empty());
        }
        other => panic!("expected ClusterUpdateFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn test_handle_bridge_command_disconnect_clears_active_context_and_emits_event() {
    let manager = Arc::new(RwLock::new(KubeManager::new_from_kubeconfig(
        Some(sample_kubeconfig()),
        OrbitConfig::default(),
    )));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let mut tracker = BridgeTaskTracker::default();

    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::SwitchCluster {
            cluster_id: "dev-ctx".to_string(),
            generation: 1,
        },
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;
    let _ = event_rx.recv().await.expect("switch event expected");

    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::DisconnectCluster { cluster_id: None, generation: 2 },
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;

    let ev = event_rx
        .recv()
        .await
        .expect("ClusterDisconnected event expected");
    match ev {
        ClusterBridgeEvent::ClusterDisconnected {
            generation,
            previous_cluster_id,
            clusters,
            ..
        } => {
            assert_eq!(generation, 2);
            assert_eq!(previous_cluster_id.as_deref(), Some("dev-ctx"));
            assert!(clusters.iter().all(|c| c.status == "offline"));
        }
        other => panic!("expected ClusterDisconnected, got {other:?}"),
    }

    let guard = manager.read().await;
    assert!(guard.active_context.is_none());
    assert!(guard.connections.is_empty());
}

#[tokio::test]
async fn test_bridge_task_tracker_aborts_in_flight_requests_on_disconnect() {
    let manager = Arc::new(RwLock::new(KubeManager::new_from_kubeconfig(
        Some(sample_kubeconfig()),
        OrbitConfig::default(),
    )));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let mut tracker = BridgeTaskTracker::default();

    let dropped = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let dropped_clone = Arc::clone(&dropped);
    struct AbortGuard(Arc<std::sync::atomic::AtomicBool>);
    impl Drop for AbortGuard {
        fn drop(&mut self) {
            self.0.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }

    tracker.spawn_for_cluster("ctx-a", async move {
        let _guard = AbortGuard(dropped_clone);
        std::future::pending::<()>().await;
    });
    tokio::task::yield_now().await;
    assert!(!dropped.load(std::sync::atomic::Ordering::SeqCst));

    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::DisconnectCluster {
            cluster_id: Some("ctx-a".to_string()),
            generation: 1,
        },
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;
    tokio::task::yield_now().await;

    assert!(
        dropped.load(std::sync::atomic::Ordering::SeqCst),
        "in-flight tracked task should be aborted on DisconnectCluster"
    );
    let ev = event_rx.recv().await.expect("ClusterDisconnected expected");
    assert!(matches!(ev, ClusterBridgeEvent::ClusterDisconnected { .. }));
}

#[tokio::test]
async fn test_handle_bridge_command_disconnect_then_switch_reconnects_cleanly() {
    let manager = Arc::new(RwLock::new(KubeManager::new_from_kubeconfig(
        Some(sample_kubeconfig()),
        OrbitConfig::default(),
    )));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let mut tracker = BridgeTaskTracker::default();

    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::SwitchCluster {
            cluster_id: "dev-ctx".to_string(),
            generation: 1,
        },
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;
    let _ = event_rx.recv().await.expect("first switch event");

    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::DisconnectCluster { cluster_id: None, generation: 2 },
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;
    let _ = event_rx.recv().await.expect("disconnect event");

    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::SwitchCluster {
            cluster_id: "dev-ctx".to_string(),
            generation: 3,
        },
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;

    let ev = event_rx.recv().await.expect("second switch event");
    match ev {
        ClusterBridgeEvent::ClusterUnreachable { outcome, .. }
        | ClusterBridgeEvent::ClusterConnected { outcome, .. } => {
            assert_eq!(outcome.context_name, "dev-ctx");
        }
        other => panic!("expected ClusterConnected or ClusterUnreachable, got {other:?}"),
    }
    let guard = manager.read().await;
    assert_eq!(guard.active_context.as_deref(), Some("dev-ctx"));
}

#[tokio::test]
async fn test_scale_workload_without_active_client_emits_action_failed() {
    let manager = Arc::new(RwLock::new(KubeManager::new_from_kubeconfig(
        Some(sample_kubeconfig()),
        OrbitConfig::default(),
    )));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let mut tracker = BridgeTaskTracker::default();

    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::ScaleWorkload {
            cluster_id: "dev-ctx".to_string(),
            namespace: "default".to_string(),
            kind: "Deployment".to_string(),
            name: "web".to_string(),
            replicas: 3,
        },
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;

    let ev = event_rx
        .recv()
        .await
        .expect("WorkloadActionFailed expected");
    match ev {
        ClusterBridgeEvent::WorkloadActionFailed {
            cluster_id,
            action,
            kind,
            namespace,
            name,
            message,
        } => {
            assert_eq!(cluster_id, "dev-ctx");
            assert_eq!(action, WorkloadActionKind::Scale);
            assert_eq!(kind, "Deployment");
            assert_eq!(namespace, "default");
            assert_eq!(name, "web");
            assert!(message.contains("No active Kubernetes client"));
        }
        other => panic!("expected WorkloadActionFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn test_restart_workload_without_active_client_emits_action_failed() {
    let manager = Arc::new(RwLock::new(KubeManager::new_from_kubeconfig(
        Some(sample_kubeconfig()),
        OrbitConfig::default(),
    )));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let mut tracker = BridgeTaskTracker::default();

    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::RestartWorkload {
            cluster_id: "dev-ctx".to_string(),
            namespace: "prod".to_string(),
            kind: "StatefulSet".to_string(),
            name: "db".to_string(),
        },
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;

    let ev = event_rx
        .recv()
        .await
        .expect("WorkloadActionFailed expected");
    match ev {
        ClusterBridgeEvent::WorkloadActionFailed {
            cluster_id,
            action,
            kind,
            namespace,
            name,
            message,
        } => {
            assert_eq!(cluster_id, "dev-ctx");
            assert_eq!(action, WorkloadActionKind::Restart);
            assert_eq!(kind, "StatefulSet");
            assert_eq!(namespace, "prod");
            assert_eq!(name, "db");
            assert!(message.contains("No active Kubernetes client"));
        }
        other => panic!("expected WorkloadActionFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn test_restart_pod_without_active_client_emits_action_failed() {
    let manager = Arc::new(RwLock::new(KubeManager::new_from_kubeconfig(
        Some(sample_kubeconfig()),
        OrbitConfig::default(),
    )));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let mut tracker = BridgeTaskTracker::default();

    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::RestartPod {
            cluster_id: "dev-ctx".to_string(),
            namespace: "default".to_string(),
            name: "api-0".to_string(),
        },
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;

    let ev = event_rx
        .recv()
        .await
        .expect("WorkloadActionFailed expected");
    match ev {
        ClusterBridgeEvent::WorkloadActionFailed {
            cluster_id,
            action,
            kind,
            namespace,
            name,
            message,
        } => {
            assert_eq!(cluster_id, "dev-ctx");
            assert_eq!(action, WorkloadActionKind::RestartPod);
            assert_eq!(kind, "Pod");
            assert_eq!(namespace, "default");
            assert_eq!(name, "api-0");
            assert!(message.contains("No active Kubernetes client"));
        }
        other => panic!("expected WorkloadActionFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn test_trigger_cronjob_without_active_client_emits_action_failed() {
    let manager = Arc::new(RwLock::new(KubeManager::new_from_kubeconfig(
        Some(sample_kubeconfig()),
        OrbitConfig::default(),
    )));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let mut tracker = BridgeTaskTracker::default();

    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::TriggerCronJob {
            cluster_id: "dev-ctx".to_string(),
            namespace: "batch".to_string(),
            name: "nightly".to_string(),
        },
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;

    let ev = event_rx
        .recv()
        .await
        .expect("WorkloadActionFailed expected");
    match ev {
        ClusterBridgeEvent::WorkloadActionFailed {
            cluster_id,
            action,
            kind,
            namespace,
            name,
            message,
        } => {
            assert_eq!(cluster_id, "dev-ctx");
            assert_eq!(action, WorkloadActionKind::TriggerCronJob);
            assert_eq!(kind, "CronJob");
            assert_eq!(namespace, "batch");
            assert_eq!(name, "nightly");
            assert!(message.contains("No active Kubernetes client"));
        }
        other => panic!("expected WorkloadActionFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn test_delete_resource_without_active_client_emits_action_failed() {
    let manager = Arc::new(RwLock::new(KubeManager::new_from_kubeconfig(
        Some(sample_kubeconfig()),
        OrbitConfig::default(),
    )));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let mut tracker = BridgeTaskTracker::default();

    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::DeleteResource {
            cluster_id: "dev-ctx".to_string(),
            namespace: Some("default".to_string()),
            kind: "Pod".to_string(),
            name: "web-0".to_string(),
        },
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;

    let ev = event_rx
        .recv()
        .await
        .expect("WorkloadActionFailed expected");
    match ev {
        ClusterBridgeEvent::WorkloadActionFailed {
            cluster_id,
            action,
            kind,
            namespace,
            name,
            message,
        } => {
            assert_eq!(cluster_id, "dev-ctx");
            assert_eq!(action, WorkloadActionKind::Delete);
            assert_eq!(kind, "Pod");
            assert_eq!(namespace, "default");
            assert_eq!(name, "web-0");
            assert!(message.contains("No active Kubernetes client"));
        }
        other => panic!("expected WorkloadActionFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn test_delete_cluster_scoped_resource_without_active_client_emits_empty_namespace() {
    let manager = Arc::new(RwLock::new(KubeManager::new_from_kubeconfig(
        Some(sample_kubeconfig()),
        OrbitConfig::default(),
    )));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let mut tracker = BridgeTaskTracker::default();

    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::DeleteResource {
            cluster_id: "dev-ctx".to_string(),
            namespace: None,
            kind: "Node".to_string(),
            name: "worker-1".to_string(),
        },
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;

    let ev = event_rx
        .recv()
        .await
        .expect("WorkloadActionFailed expected");
    match ev {
        ClusterBridgeEvent::WorkloadActionFailed {
            cluster_id,
            action,
            kind,
            namespace,
            name,
            message,
        } => {
            assert_eq!(cluster_id, "dev-ctx");
            assert_eq!(action, WorkloadActionKind::Delete);
            assert_eq!(kind, "Node");
            assert_eq!(namespace, "");
            assert_eq!(name, "worker-1");
            assert!(message.contains("No active Kubernetes client"));
        }
        other => panic!("expected WorkloadActionFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn test_update_workload_image_without_active_client_emits_failure() {
    let manager = Arc::new(RwLock::new(KubeManager::new_from_kubeconfig(
        Some(sample_kubeconfig()),
        OrbitConfig::default(),
    )));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let mut tracker = BridgeTaskTracker::default();

    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::UpdateWorkloadImage {
            cluster_id: "dev-ctx".to_string(),
            namespace: "default".to_string(),
            kind: "Deployment".to_string(),
            name: "web".to_string(),
            container_name: "app".to_string(),
            image: "nginx:1.27".to_string(),
        },
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;

    let ev = event_rx
        .recv()
        .await
        .expect("WorkloadActionFailed expected");
    match ev {
        ClusterBridgeEvent::WorkloadActionFailed {
            cluster_id,
            action,
            kind,
            namespace,
            name,
            message,
        } => {
            assert_eq!(cluster_id, "dev-ctx");
            assert_eq!(action, WorkloadActionKind::UpdateImage);
            assert_eq!(kind, "Deployment");
            assert_eq!(namespace, "default");
            assert_eq!(name, "web");
            assert!(message.contains("No active Kubernetes client"));
        }
        other => panic!("expected WorkloadActionFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn test_log_stream_registry_stop_cancels_only_target_stream() {
    let mut registry = LogStreamRegistry::default();
    let (tx1, rx1) = tokio::sync::oneshot::channel::<()>();
    let (tx2, mut rx2) = tokio::sync::oneshot::channel::<()>();
    let h1 = tokio::spawn(std::future::pending::<()>()).abort_handle();
    let h2 = tokio::spawn(std::future::pending::<()>()).abort_handle();

    registry.register("ctx-a", 1, vec![tx1], vec![h1]);
    registry.register("ctx-a", 2, vec![tx2], vec![h2]);
    assert_eq!(registry.active_count(), 2);

    registry.stop(1);
    assert_eq!(registry.active_count(), 1);
    assert!(rx1.await.is_ok());
    assert!(matches!(
        rx2.try_recv(),
        Err(tokio::sync::oneshot::error::TryRecvError::Empty)
    ));
}

#[tokio::test]
async fn test_log_stream_registry_stop_all_cancels_all_streams() {
    let mut registry = LogStreamRegistry::default();
    let (tx1, rx1) = tokio::sync::oneshot::channel::<()>();
    let (tx2, rx2) = tokio::sync::oneshot::channel::<()>();
    let h1 = tokio::spawn(std::future::pending::<()>()).abort_handle();
    let h2 = tokio::spawn(std::future::pending::<()>()).abort_handle();

    registry.register("ctx-a", 10, vec![tx1], vec![h1]);
    registry.register("ctx-a", 20, vec![tx2], vec![h2]);
    registry.stop_all();

    assert_eq!(registry.active_count(), 0);
    assert!(rx1.await.is_ok());
    assert!(rx2.await.is_ok());
}

#[tokio::test]
async fn test_start_log_stream_without_active_client_emits_error_and_ended() {
    let manager = Arc::new(RwLock::new(KubeManager::new_from_kubeconfig(
        Some(sample_kubeconfig()),
        OrbitConfig::default(),
    )));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let mut tracker = BridgeTaskTracker::default();

    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::StartLogStream {
            cluster_id: "dev-ctx".to_string(),
            stream_id: 7,
            namespace: "default".to_string(),
            workload_kind: "Deployment".to_string(),
            workload_name: "api".to_string(),
            pod_filter: None,
            container_filter: None,
            tail_lines: 50,
            since_seconds: None,
            previous: false,
            include_unavailable_pods: false,
        },
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;

    let ev1 = tokio::time::timeout(std::time::Duration::from_secs(2), event_rx.recv())
        .await
        .expect("timed out waiting for LogStreamStatus");
    assert!(matches!(
        ev1,
        Some(ClusterBridgeEvent::LogStreamStatus {
            stream_id: 7,
            is_error: true,
            ..
        })
    ));
    let ev2 = tokio::time::timeout(std::time::Duration::from_secs(2), event_rx.recv())
        .await
        .expect("timed out waiting for LogStreamEnded");
    assert!(matches!(
        ev2,
        Some(ClusterBridgeEvent::LogStreamEnded { stream_id: 7, .. })
    ));
}

#[tokio::test]
async fn test_switch_and_disconnect_cluster_stops_active_log_streams() {
    let manager = Arc::new(RwLock::new(KubeManager::new_from_kubeconfig(
        Some(sample_kubeconfig()),
        OrbitConfig::default(),
    )));
    let (event_tx, _event_rx) = mpsc::unbounded_channel();
    let mut tracker = BridgeTaskTracker::default();

    let (tx1, rx1) = tokio::sync::oneshot::channel::<()>();
    let h1 = tokio::spawn(std::future::pending::<()>()).abort_handle();
    tracker.log_streams.register("ctx-a", 99, vec![tx1], vec![h1]);
    assert_eq!(tracker.log_streams.active_count(), 1);

    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::DisconnectCluster {
            cluster_id: Some("ctx-a".to_string()),
            generation: 1,
        },
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;

    assert_eq!(tracker.log_streams.active_count(), 0);
    assert!(rx1.await.is_ok());
}

#[tokio::test]
async fn test_bridge_load_port_forwards_emits_persisted_entries_for_active_cluster() {
    let _guard = orbit_core::config::TestConfigDirGuard::new("gpui_bridge_load_pf");
    let pf_a = orbit_core::kubernetes::port_forward::PersistedPortForward {
        id: "default/Service/api:8080:80".to_string(),
        cluster_id: "ctx-a".to_string(),
        namespace: "default".to_string(),
        kind: "Service".to_string(),
        name: "api".to_string(),
        local_port: 8080,
        remote_port: 80,
    };
    let pf_b = orbit_core::kubernetes::port_forward::PersistedPortForward {
        id: "default/Pod/web:3000:3000".to_string(),
        cluster_id: "ctx-b".to_string(),
        namespace: "default".to_string(),
        kind: "Pod".to_string(),
        name: "web".to_string(),
        local_port: 3000,
        remote_port: 3000,
    };
    orbit_core::kubernetes::port_forward::add_persisted_port_forward(pf_a.clone());
    orbit_core::kubernetes::port_forward::add_persisted_port_forward(pf_b);

    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let mut tracker = BridgeTaskTracker::default();

    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::LoadPortForwards {
            cluster_id: "ctx-a".to_string(),
            generation: 3,
        },
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;

    let ev = tokio::time::timeout(std::time::Duration::from_secs(2), event_rx.recv())
        .await
        .expect("timed out waiting for PortForwardsLoaded");
    match ev {
        Some(ClusterBridgeEvent::PortForwardsLoaded {
            cluster_id,
            generation,
            port_forwards,
        }) => {
            assert_eq!(cluster_id, "ctx-a");
            assert_eq!(generation, 3);
            assert_eq!(port_forwards, vec![pf_a]);
        }
        other => panic!("unexpected event: {other:?}"),
    }
}

#[tokio::test]
async fn test_bridge_stop_all_port_forwards_clears_persisted_and_emits_cleared() {
    let _guard = orbit_core::config::TestConfigDirGuard::new("gpui_bridge_stop_all_pf");
    let pf = orbit_core::kubernetes::port_forward::PersistedPortForward {
        id: "default/Service/api:8080:80".to_string(),
        cluster_id: "ctx-a".to_string(),
        namespace: "default".to_string(),
        kind: "Service".to_string(),
        name: "api".to_string(),
        local_port: 8080,
        remote_port: 80,
    };
    orbit_core::kubernetes::port_forward::add_persisted_port_forward(pf);

    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let mut tracker = BridgeTaskTracker::default();

    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::StopAllPortForwards {
            cluster_id: "ctx-a".to_string(),
        },
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;

    let ev = tokio::time::timeout(std::time::Duration::from_secs(2), event_rx.recv())
        .await
        .expect("timed out waiting for PortForwardsCleared");
    assert!(matches!(
        ev,
        Some(ClusterBridgeEvent::PortForwardsCleared { ref cluster_id }) if cluster_id == "ctx-a"
    ));
    assert!(orbit_core::kubernetes::port_forward::get_persisted_for_cluster("ctx-a").is_empty());
}

#[tokio::test]
async fn test_bridge_disconnect_stops_active_port_forward_tasks() {
    let manager = Arc::new(RwLock::new(KubeManager::new_from_kubeconfig(
        Some(sample_kubeconfig()),
        OrbitConfig::default(),
    )));
    let (tx, mut rx) = tokio::sync::oneshot::channel::<()>();
    let handle = tokio::spawn(async move {
        let _ = (&mut rx).await;
    });
    {
        let mut guard = manager.write().await;
        guard
            .port_forward_cancel
            .entry("dev-ctx".to_string())
            .or_default()
            .insert("default/Pod/demo:8080:80".to_string(), (tx, handle));
    }

    let (event_tx, _event_rx) = mpsc::unbounded_channel();
    let mut tracker = BridgeTaskTracker::default();
    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::DisconnectCluster {
            cluster_id: Some("dev-ctx".to_string()),
            generation: 1,
        },
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;

    let guard = manager.read().await;
    assert!(guard.port_forward_cancel.is_empty());
}

#[tokio::test]
async fn resource_watcher_registry_sync_starts_only_new_and_stops_removed_kinds() {
    let mut registry = ResourceWatcherRegistry::default();
    let mut cancel_rxs: HashMap<WatchResourceKind, watch::Receiver<bool>> = HashMap::new();
    let mut spawn_counts: HashMap<WatchResourceKind, usize> = HashMap::new();

    registry.sync(
        "ctx-a",
        1,
        &[WatchResourceKind::Namespaces, WatchResourceKind::Pods],
        |kind| {
            *spawn_counts.entry(kind).or_insert(0) += 1;
            let (tx, rx) = watch::channel(false);
            cancel_rxs.insert(kind, rx);
            ActiveResourceWatcher::new(tx, Vec::new())
        },
    );
    assert_eq!(registry.active_count(), 2);
    assert!(registry.is_active(WatchResourceKind::Namespaces));
    assert!(registry.is_active(WatchResourceKind::Pods));

    registry.sync(
        "ctx-a",
        1,
        &[
            WatchResourceKind::Namespaces,
            WatchResourceKind::Pods,
            WatchResourceKind::Deployments,
        ],
        |kind| {
            *spawn_counts.entry(kind).or_insert(0) += 1;
            let (tx, rx) = watch::channel(false);
            cancel_rxs.insert(kind, rx);
            ActiveResourceWatcher::new(tx, Vec::new())
        },
    );
    assert_eq!(registry.active_count(), 3);
    assert_eq!(spawn_counts.get(&WatchResourceKind::Namespaces), Some(&1));
    assert_eq!(spawn_counts.get(&WatchResourceKind::Pods), Some(&1));
    assert_eq!(spawn_counts.get(&WatchResourceKind::Deployments), Some(&1));

    registry.sync("ctx-a", 1, &[WatchResourceKind::Namespaces], |kind| {
        *spawn_counts.entry(kind).or_insert(0) += 1;
        let (tx, rx) = watch::channel(false);
        cancel_rxs.insert(kind, rx);
        ActiveResourceWatcher::new(tx, Vec::new())
    });
    assert_eq!(registry.active_count(), 1);
    assert!(registry.is_active(WatchResourceKind::Namespaces));
    assert!(!*cancel_rxs[&WatchResourceKind::Namespaces].borrow());
    assert!(*cancel_rxs[&WatchResourceKind::Pods].borrow());
    assert!(*cancel_rxs[&WatchResourceKind::Deployments].borrow());
}

#[tokio::test]
async fn resource_watcher_registry_resets_all_on_cluster_or_generation_change() {
    let mut registry = ResourceWatcherRegistry::default();
    let mut first_rxs = Vec::new();

    registry.sync("ctx-a", 1, &[WatchResourceKind::Namespaces], |_| {
        let (tx, rx) = watch::channel(false);
        first_rxs.push(rx);
        ActiveResourceWatcher::new(tx, Vec::new())
    });
    assert_eq!(registry.active_count(), 1);

    let mut second_rxs = Vec::new();
    registry.sync("ctx-a", 2, &[WatchResourceKind::Namespaces], |_| {
        let (tx, rx) = watch::channel(false);
        second_rxs.push(rx);
        ActiveResourceWatcher::new(tx, Vec::new())
    });
    assert!(*first_rxs[0].borrow());
    assert!(!*second_rxs[0].borrow());

    registry.sync("ctx-b", 2, &[WatchResourceKind::Pods], |_| {
        let (tx, _rx) = watch::channel(false);
        ActiveResourceWatcher::new(tx, Vec::new())
    });
    // In multi-cluster mode, syncing ctx-b keeps ctx-a's watchers alive concurrently.
    assert!(!*second_rxs[0].borrow());
    assert_eq!(registry.active_count(), 2);
    assert!(registry.is_active(WatchResourceKind::Namespaces));
    assert!(registry.is_active(WatchResourceKind::Pods));
    registry.stop_cluster("ctx-a");
    assert!(*second_rxs[0].borrow());
    assert_eq!(registry.active_count(), 1);
    assert!(registry.is_active(WatchResourceKind::Pods));
}

#[tokio::test]
async fn bridge_task_tracker_cancel_all_stops_resource_watchers() {
    let mut tracker = BridgeTaskTracker::default();
    let (tx, rx) = watch::channel(false);
    tracker
        .resource_watchers
        .sync("ctx-a", 1, &[WatchResourceKind::Pods], |_| {
            ActiveResourceWatcher::new(tx.clone(), Vec::new())
        });
    assert_eq!(tracker.resource_watchers.active_count(), 1);

    tracker.cancel_all();
    assert_eq!(tracker.resource_watchers.active_count(), 0);
    assert!(*rx.borrow());
}

#[tokio::test]
async fn cluster_cancel_relay_cancels_per_watcher_channel_on_give_up() {
    let (cluster_tx, cluster_rx) = watch::channel(false);
    let (kind_tx, mut kind_rx) = watch::channel(false);
    let _handle = spawn_cancel_relay(cluster_rx, kind_tx);

    assert!(!*kind_rx.borrow());
    let _ = cluster_tx.send(true);
    assert!(
        tokio::time::timeout(Duration::from_secs(1), kind_rx.changed())
            .await
            .is_ok()
    );
    assert!(*kind_rx.borrow());
}

#[tokio::test]
async fn resource_watcher_registry_unregisters_stopped_watcher_ids_on_sync_and_stop_all() {
    use orbit_core::kubernetes::watch_error::WatcherFailureClass;
    use orbit_core::kubernetes::watch_health::WatcherConnectionState;
    use std::time::Instant;

    let mut registry = ResourceWatcherRegistry::default();
    let (event_tx, _event_rx) = mpsc::unbounded_channel();
    let (tracker, _watch_tx, _cancel_rx) = registry.ensure_cluster_session("ctx-a", 1, &event_tx);

    registry.sync(
        "ctx-a",
        1,
        &[WatchResourceKind::Pods, WatchResourceKind::Services],
        |kind| {
            let (tx, _rx) = watch::channel(false);
            let ids = match kind {
                WatchResourceKind::Pods => vec!["pods:Pod".to_string()],
                WatchResourceKind::Services => {
                    vec!["services:Service".to_string(), "services:Endpoints".to_string()]
                }
                _ => Vec::new(),
            };
            ActiveResourceWatcher::new(tx, Vec::new()).with_watcher_ids(ids)
        },
    );

    let t0 = Instant::now();
    tracker.record_success("pods:Pod", t0);
    tracker.record_failure("services:Service", WatcherFailureClass::Unreachable, t0);
    tracker.record_failure("services:Endpoints", WatcherFailureClass::Unreachable, t0);
    assert_eq!(tracker.healthy_count(), 1);
    assert_eq!(tracker.failing_count(), 2);
    assert_eq!(tracker.state(), WatcherConnectionState::Connected);

    registry.sync("ctx-a", 1, &[WatchResourceKind::Services], |_| {
        let (tx, _rx) = watch::channel(false);
        ActiveResourceWatcher::new(tx, Vec::new())
    });
    assert_eq!(tracker.healthy_count(), 0);
    assert_eq!(tracker.failing_count(), 2);
    assert_eq!(tracker.state(), WatcherConnectionState::Degraded);

    registry.sync("ctx-a", 1, &[WatchResourceKind::Namespaces], |_| {
        let (tx, _rx) = watch::channel(false);
        ActiveResourceWatcher::new(tx, Vec::new())
            .with_watcher_ids(vec!["namespaces:Namespace".to_string()])
    });
    assert_eq!(tracker.failing_count(), 0);
    assert_eq!(tracker.state(), WatcherConnectionState::Connected);

    tracker.record_success("namespaces:Namespace", t0);
    assert_eq!(tracker.healthy_count(), 1);
    registry.stop_all();
    assert_eq!(tracker.healthy_count(), 0);
}

#[tokio::test]
async fn resource_watcher_registry_rearms_fresh_session_after_give_up_for_same_cluster_and_generation()
{
    use orbit_core::kubernetes::watch_error::WatcherFailureClass;
    use orbit_core::kubernetes::watch_health::{WATCHER_GIVE_UP_AFTER, WatcherConnectionState};
    use orbit_core::kubernetes::watchers::WatchUpdate;
    use std::time::Instant;

    let mut registry = ResourceWatcherRegistry::default();
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let mut spawn_counts: HashMap<WatchResourceKind, usize> = HashMap::new();

    let (tracker1, _watch_tx1, cancel_rx1) =
        registry.ensure_cluster_session("ctx-a", 1, &event_tx);
    registry.sync(
        "ctx-a",
        1,
        &[WatchResourceKind::Namespaces, WatchResourceKind::Pods],
        |kind| {
            *spawn_counts.entry(kind).or_insert(0) += 1;
            let (tx, _rx) = watch::channel(false);
            ActiveResourceWatcher::new(tx, Vec::new())
        },
    );

    let t0 = Instant::now();
    tracker1.record_failure("pods:Pod", WatcherFailureClass::Unreachable, t0);
    assert_eq!(
        tracker1.check_give_up(t0 + WATCHER_GIVE_UP_AFTER),
        Some(WatcherConnectionState::Suspended)
    );
    assert_eq!(tracker1.state(), WatcherConnectionState::Suspended);
    assert!(*cancel_rx1.borrow());

    let (tracker2, watch_tx2, cancel_rx2) =
        registry.ensure_cluster_session("ctx-a", 1, &event_tx);
    registry.sync(
        "ctx-a",
        1,
        &[
            WatchResourceKind::Namespaces,
            WatchResourceKind::Pods,
            WatchResourceKind::Deployments,
        ],
        |kind| {
            *spawn_counts.entry(kind).or_insert(0) += 1;
            let (tx, _rx) = watch::channel(false);
            ActiveResourceWatcher::new(tx, Vec::new())
        },
    );

    assert_eq!(tracker2.state(), WatcherConnectionState::Connected);
    assert!(!*cancel_rx2.borrow());
    assert!(!watch_tx2.is_closed());
    assert_eq!(spawn_counts.get(&WatchResourceKind::Namespaces), Some(&2));
    assert_eq!(spawn_counts.get(&WatchResourceKind::Pods), Some(&2));
    assert_eq!(spawn_counts.get(&WatchResourceKind::Deployments), Some(&1));
    assert_eq!(registry.active_count(), 3);

    watch_tx2
        .send(ResourceWatchPayload::Namespaces(WatchUpdate::Reset(
            Vec::new(),
        )))
        .await
        .expect("fresh watch_tx should accept payload");
    let forwarded = tokio::time::timeout(Duration::from_secs(2), event_rx.recv())
        .await
        .expect("fresh forwarder should deliver event before timeout")
        .expect("event_rx should stay open");
    assert!(matches!(
        forwarded,
        ClusterBridgeEvent::ResourceWatchUpdated {
            cluster_id,
            generation: 1,
            payload: ResourceWatchPayload::Namespaces(WatchUpdate::Reset(items)),
        } if cluster_id == "ctx-a" && items.is_empty()
    ));

    registry.stop_all();
}

#[tokio::test]
async fn resource_watcher_registry_sync_directly_resets_after_give_up() {
    use orbit_core::kubernetes::watch_error::WatcherFailureClass;
    use orbit_core::kubernetes::watch_health::{WATCHER_GIVE_UP_AFTER, WatcherConnectionState};
    use std::time::Instant;

    let mut registry = ResourceWatcherRegistry::default();
    let (event_tx, _event_rx) = mpsc::unbounded_channel();
    let mut spawn_counts: HashMap<WatchResourceKind, usize> = HashMap::new();

    let (tracker1, _watch_tx1, _cancel_rx1) =
        registry.ensure_cluster_session("ctx-a", 1, &event_tx);
    registry.sync("ctx-a", 1, &[WatchResourceKind::Pods], |kind| {
        *spawn_counts.entry(kind).or_insert(0) += 1;
        let (tx, _rx) = watch::channel(false);
        ActiveResourceWatcher::new(tx, Vec::new())
    });

    let t0 = Instant::now();
    tracker1.record_failure("pods:Pod", WatcherFailureClass::Unreachable, t0);
    assert_eq!(
        tracker1.check_give_up(t0 + WATCHER_GIVE_UP_AFTER),
        Some(WatcherConnectionState::Suspended)
    );

    registry.sync("ctx-a", 1, &[WatchResourceKind::Pods], |kind| {
        *spawn_counts.entry(kind).or_insert(0) += 1;
        let (tx, _rx) = watch::channel(false);
        ActiveResourceWatcher::new(tx, Vec::new())
    });

    assert_eq!(spawn_counts.get(&WatchResourceKind::Pods), Some(&2));
    assert_eq!(registry.active_count(), 1);
    registry.stop_all();
}

#[tokio::test]
async fn test_forward_log_stream_messages_coalesces_adjacent_pod_chunks_within_interval() {
    use orbit_core::kubernetes::logs::LogStreamMessage;

    let (msg_tx, msg_rx) = mpsc::unbounded_channel();
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    let fwd = tokio::spawn(forward_log_stream_messages(
        "ctx-a".to_string(),
        42,
        msg_rx,
        event_tx,
    ));

    let _ = msg_tx.send(LogStreamMessage::Lines {
        pod: "pod-a".to_string(),
        container: "app".to_string(),
        lines: vec!["a1".to_string()],
    });
    let _ = msg_tx.send(LogStreamMessage::Lines {
        pod: "pod-a".to_string(),
        container: "app".to_string(),
        lines: vec!["a2".to_string()],
    });
    let _ = msg_tx.send(LogStreamMessage::Lines {
        pod: "pod-b".to_string(),
        container: "sidecar".to_string(),
        lines: vec!["b1".to_string()],
    });

    let ev1 = tokio::time::timeout(Duration::from_secs(1), event_rx.recv())
        .await
        .expect("timed out waiting for batch")
        .expect("expected LogLinesBatch");

    match ev1 {
        ClusterBridgeEvent::LogLinesBatch {
            cluster_id,
            stream_id,
            chunks,
        } => {
            assert_eq!(cluster_id, "ctx-a");
            assert_eq!(stream_id, 42);
            assert_eq!(
                chunks,
                vec![
                    LogLineChunk {
                        pod: "pod-a".to_string(),
                        container: "app".to_string(),
                        lines: vec!["a1".to_string(), "a2".to_string()],
                    },
                    LogLineChunk {
                        pod: "pod-b".to_string(),
                        container: "sidecar".to_string(),
                        lines: vec!["b1".to_string()],
                    },
                ]
            );
        }
        other => panic!("expected LogLinesBatch, got {other:?}"),
    }

    drop(msg_tx);
    let ev2 = tokio::time::timeout(Duration::from_secs(1), event_rx.recv())
        .await
        .expect("timed out waiting for ended")
        .expect("expected LogStreamEnded");
    assert!(matches!(
        ev2,
        ClusterBridgeEvent::LogStreamEnded {
            cluster_id,
            stream_id: 42,
        } if cluster_id == "ctx-a"
    ));
    let _ = fwd.await;
}

#[tokio::test]
async fn test_forward_log_stream_messages_flushes_immediately_at_max_batch_lines() {
    use orbit_core::kubernetes::logs::LogStreamMessage;

    let (msg_tx, msg_rx) = mpsc::unbounded_channel();
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    let fwd = tokio::spawn(forward_log_stream_messages(
        "ctx-a".to_string(),
        7,
        msg_rx,
        event_tx,
    ));

    let big_lines: Vec<String> = (0..LOG_BRIDGE_MAX_BATCH_LINES)
        .map(|i| format!("line-{i}"))
        .collect();
    let _ = msg_tx.send(LogStreamMessage::Lines {
        pod: "pod-a".to_string(),
        container: "app".to_string(),
        lines: big_lines,
    });

    let ev = tokio::time::timeout(Duration::from_millis(100), event_rx.recv())
        .await
        .expect("should flush immediately at max batch lines")
        .expect("expected LogLinesBatch");

    match ev {
        ClusterBridgeEvent::LogLinesBatch { chunks, .. } => {
            let total: usize = chunks.iter().map(|c| c.lines.len()).sum();
            assert_eq!(total, LOG_BRIDGE_MAX_BATCH_LINES);
        }
        other => panic!("expected LogLinesBatch, got {other:?}"),
    }

    drop(msg_tx);
    let _ = fwd.await;
}

#[tokio::test]
async fn test_forward_log_stream_messages_bounds_burst_to_max_batch_lines() {
    use orbit_core::kubernetes::logs::LogStreamMessage;

    let (msg_tx, msg_rx) = mpsc::unbounded_channel();
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    let fwd = tokio::spawn(forward_log_stream_messages(
        "ctx-burst".to_string(),
        13,
        msg_rx,
        event_tx,
    ));

    // Send 50 messages x 25 lines = 1,250 lines (> LOG_BRIDGE_MAX_BATCH_LINES = 1,000).
    for msg_idx in 0..50 {
        let lines: Vec<String> = (0..25)
            .map(|line_idx| format!("msg-{msg_idx}-line-{line_idx}"))
            .collect();
        let _ = msg_tx.send(LogStreamMessage::Lines {
            pod: "pod-burst".to_string(),
            container: "app".to_string(),
            lines,
        });
    }

    let first = tokio::time::timeout(Duration::from_millis(100), event_rx.recv())
        .await
        .expect("should flush immediately once multi-message burst reaches max batch lines")
        .expect("expected first LogLinesBatch");

    match first {
        ClusterBridgeEvent::LogLinesBatch { chunks, .. } => {
            let total: usize = chunks.iter().map(|c| c.lines.len()).sum();
            assert_eq!(total, LOG_BRIDGE_MAX_BATCH_LINES);
        }
        other => panic!("expected LogLinesBatch, got {other:?}"),
    }

    drop(msg_tx);
    let second = tokio::time::timeout(Duration::from_secs(1), event_rx.recv())
        .await
        .expect("timed out waiting for remaining lines")
        .expect("expected second LogLinesBatch");

    match second {
        ClusterBridgeEvent::LogLinesBatch { chunks, .. } => {
            let total: usize = chunks.iter().map(|c| c.lines.len()).sum();
            assert_eq!(total, 250);
        }
        other => panic!("expected trailing LogLinesBatch, got {other:?}"),
    }

    let _ = fwd.await;
}

#[tokio::test]
async fn test_forward_log_stream_messages_flushes_pending_before_error_and_ended() {
    use orbit_core::kubernetes::logs::LogStreamMessage;

    let (msg_tx, msg_rx) = mpsc::unbounded_channel();
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    let fwd = tokio::spawn(forward_log_stream_messages(
        "ctx-a".to_string(),
        9,
        msg_rx,
        event_tx,
    ));

    let _ = msg_tx.send(LogStreamMessage::SystemNotice {
        pod: "pod-a".to_string(),
        container: "app".to_string(),
        message: "notice".to_string(),
    });
    let _ = msg_tx.send(LogStreamMessage::Error {
        pod: "pod-a".to_string(),
        message: "boom".to_string(),
    });
    drop(msg_tx);

    let ev1 = tokio::time::timeout(Duration::from_secs(1), event_rx.recv())
        .await
        .expect("timed out")
        .expect("ev1");
    assert!(matches!(ev1, ClusterBridgeEvent::LogLinesBatch { .. }));

    let ev2 = tokio::time::timeout(Duration::from_secs(1), event_rx.recv())
        .await
        .expect("timed out")
        .expect("ev2");
    assert!(matches!(
        ev2,
        ClusterBridgeEvent::LogStreamStatus {
            cluster_id,
            stream_id: 9,
            message,
            is_error: true,
        } if cluster_id == "ctx-a" && message == "boom"
    ));

    let ev3 = tokio::time::timeout(Duration::from_secs(1), event_rx.recv())
        .await
        .expect("timed out")
        .expect("ev3");
    assert!(matches!(
        ev3,
        ClusterBridgeEvent::LogStreamEnded {
            cluster_id,
            stream_id: 9,
        } if cluster_id == "ctx-a"
    ));
    let _ = fwd.await;
}

#[tokio::test]
async fn test_forward_log_stream_emits_reconnecting_and_connected_events() {
    use orbit_core::kubernetes::logs::LogStreamMessage;

    let (msg_tx, msg_rx) = mpsc::unbounded_channel();
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    let fwd = tokio::spawn(forward_log_stream_messages(
        "ctx-b".to_string(),
        12,
        msg_rx,
        event_tx,
    ));

    let _ = msg_tx.send(LogStreamMessage::Reconnecting {
        pod: "pod-b".to_string(),
        container: "app".to_string(),
        attempt: 2,
        delay_secs: 2,
        reason: "Log stream ended".to_string(),
    });
    let _ = msg_tx.send(LogStreamMessage::Connected {
        pod: "pod-b".to_string(),
        container: "app".to_string(),
    });
    let _ = msg_tx.send(LogStreamMessage::PreviousUnavailable {
        pod: "pod-b".to_string(),
        container: "app".to_string(),
        message: "No previous terminated container logs available for this pod.".to_string(),
    });
    drop(msg_tx);

    let ev1 = tokio::time::timeout(Duration::from_secs(1), event_rx.recv())
        .await
        .expect("timed out")
        .expect("ev1");
    assert!(matches!(
        ev1,
        ClusterBridgeEvent::LogStreamStatus {
            cluster_id,
            stream_id: 12,
            message,
            is_error: false,
        } if cluster_id == "ctx-b" && message.contains("2s") && message.contains("attempt 2")
    ));

    let ev2 = tokio::time::timeout(Duration::from_secs(1), event_rx.recv())
        .await
        .expect("timed out")
        .expect("ev2");
    assert!(matches!(
        ev2,
        ClusterBridgeEvent::LogStreamConnected {
            cluster_id,
            stream_id: 12,
        } if cluster_id == "ctx-b"
    ));

    let ev_prev = tokio::time::timeout(Duration::from_secs(1), event_rx.recv())
        .await
        .expect("timed out")
        .expect("ev_prev");
    assert!(matches!(
        ev_prev,
        ClusterBridgeEvent::LogStreamStatus {
            cluster_id,
            stream_id: 12,
            message,
            is_error: false,
        } if cluster_id == "ctx-b" && message.contains("No previous terminated container logs")
    ));

    let ev3 = tokio::time::timeout(Duration::from_secs(1), event_rx.recv())
        .await
        .expect("timed out")
        .expect("ev3");
    assert!(matches!(
        ev3,
        ClusterBridgeEvent::LogStreamEnded {
            cluster_id,
            stream_id: 12,
        } if cluster_id == "ctx-b"
    ));
    let _ = fwd.await;
}

#[tokio::test]
async fn test_create_resource_without_active_client_emits_create_failed() {
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(
        ClusterBridgeCommand::CreateResource {
            cluster_id: "missing-ctx".to_string(),
            request_id: 42,
            kind: "Deployment".to_string(),
            namespace: Some("default".to_string()),
            raw_json: serde_json::json!({
                "apiVersion": "apps/v1",
                "kind": "Deployment",
                "metadata": { "name": "web", "namespace": "default" }
            }),
        },
        &manager,
        &event_tx,
    )
    .await;

    let event = event_rx
        .recv()
        .await
        .expect("Expected ResourceCreateFailed event");
    match event {
        ClusterBridgeEvent::ResourceCreateFailed {
            cluster_id,
            request_id,
            kind,
            namespace,
            message,
        } => {
            assert_eq!(cluster_id, "missing-ctx");
            assert_eq!(request_id, 42);
            assert_eq!(kind, "Deployment");
            assert_eq!(namespace.as_deref(), Some("default"));
            assert!(
                message.contains("No active Kubernetes client"),
                "unexpected error message: {message}"
            );
        }
        other => panic!("Expected ResourceCreateFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn test_bulk_workload_action_result_aggregation_and_summary() {
    use crate::state::{BulkActionTarget, BulkWorkloadActionKind, format_bulk_action_summary};

    // 1. Aggregation tallies succeeded, failed, and preserves first_error
    let (ok, fail, first_err) = commands::actions::aggregate_bulk_action_results([
        Ok(()),
        Err("forbidden".to_string()),
        Ok(()),
        Err("not found".to_string()),
    ]);
    assert_eq!(ok, 2);
    assert_eq!(fail, 2);
    assert_eq!(first_err.as_deref(), Some("forbidden"));

    // 2. Summary formatting across all-ok, partial failure, and all-failed
    let (title, msg) = format_bulk_action_summary(
        BulkWorkloadActionKind::Scale { replicas: 3 },
        "Deployment",
        3,
        0,
        None,
    );
    assert_eq!(title, "Scaled 3 Deployment(s)");
    assert!(msg.contains("to 3 replica(s)"));

    let (title, msg) = format_bulk_action_summary(
        BulkWorkloadActionKind::Delete,
        "Pod",
        1,
        2,
        Some("rbac denied"),
    );
    assert_eq!(title, "Bulk Terminate partially failed");
    assert!(msg.contains("Terminated 1 Pod(s)"));
    assert!(msg.contains("2 failed"));
    assert!(msg.contains("rbac denied"));

    let (title, msg) = format_bulk_action_summary(
        BulkWorkloadActionKind::Redeploy,
        "StatefulSet",
        0,
        2,
        Some("timeout"),
    );
    assert_eq!(title, "Bulk Redeploy failed");
    assert!(msg.contains("timeout"));

    // 3. Bridge command without active client emits BulkWorkloadActionCompleted with failed count
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(
        ClusterBridgeCommand::ExecuteBulkWorkloadAction {
            cluster_id: "missing-ctx".to_string(),
            kind: "Deployment".to_string(),
            action: BulkWorkloadActionKind::Delete,
            targets: vec![
                BulkActionTarget {
                    kind: None,
                    namespace: Some("default".to_string()),
                    name: "web".to_string(),
                },
                BulkActionTarget {
                    kind: None,
                    namespace: Some("default".to_string()),
                    name: "api".to_string(),
                },
            ],
        },
        &manager,
        &event_tx,
    )
    .await;

    let event = event_rx
        .recv()
        .await
        .expect("Expected BulkWorkloadActionCompleted event");
    match event {
        ClusterBridgeEvent::BulkWorkloadActionCompleted {
            cluster_id,
            kind,
            action,
            targets,
            failed_targets,
            succeeded,
            failed,
            first_error,
        } => {
            assert_eq!(cluster_id, "missing-ctx");
            assert_eq!(kind, "Deployment");
            assert_eq!(action, BulkWorkloadActionKind::Delete);
            assert_eq!(targets.len(), 2);
            assert_eq!(failed_targets.len(), 2);
            assert_eq!(succeeded, 0);
            assert_eq!(failed, 2);
            assert!(
                first_error
                    .as_deref()
                    .unwrap_or_default()
                    .contains("No active Kubernetes client")
            );
        }
        other => panic!("Expected BulkWorkloadActionCompleted, got {other:?}"),
    }
}

#[test]
fn test_map_terminal_stream_event_preserves_all_variants() {
    use crate::bridge::commands::streams::map_terminal_stream_event;
    use orbit_core::terminal::TerminalStreamEvent;

    match map_terminal_stream_event(TerminalStreamEvent::Started {
        session_id: "s-1".to_string(),
        shell: "pwsh".to_string(),
    }) {
        ClusterBridgeEvent::TerminalStarted { session_id, shell } => {
            assert_eq!(session_id, "s-1");
            assert_eq!(shell, "pwsh");
        }
        other => panic!("Expected TerminalStarted, got {other:?}"),
    }

    match map_terminal_stream_event(TerminalStreamEvent::Output {
        session_id: "s-1".to_string(),
        data: vec![0x1b, b'[', b'3', b'2', b'm'],
    }) {
        ClusterBridgeEvent::TerminalOutput { session_id, data } => {
            assert_eq!(session_id, "s-1");
            assert_eq!(data, vec![0x1b, b'[', b'3', b'2', b'm']);
        }
        other => panic!("Expected TerminalOutput, got {other:?}"),
    }

    match map_terminal_stream_event(TerminalStreamEvent::Closed {
        session_id: "s-1".to_string(),
        exit_code: Some(0),
    }) {
        ClusterBridgeEvent::TerminalClosed {
            session_id,
            exit_code,
        } => {
            assert_eq!(session_id, "s-1");
            assert_eq!(exit_code, Some(0));
        }
        other => panic!("Expected TerminalClosed, got {other:?}"),
    }

    match map_terminal_stream_event(TerminalStreamEvent::Error {
        session_id: "s-1".to_string(),
        message: "boom".to_string(),
    }) {
        ClusterBridgeEvent::TerminalError {
            session_id,
            message,
        } => {
            assert_eq!(session_id, "s-1");
            assert_eq!(message, "boom");
        }
        other => panic!("Expected TerminalError, got {other:?}"),
    }
}

#[tokio::test]
async fn test_bridge_open_pod_terminal_without_active_client_emits_error() {
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(
        ClusterBridgeCommand::OpenPodTerminal {
            cluster_id: "missing-ctx".to_string(),
            session_id: "pod-term-1".to_string(),
            namespace: "default".to_string(),
            pod: "api-0".to_string(),
            container: None,
            cols: 80,
            rows: 24,
        },
        &manager,
        &event_tx,
    )
    .await;

    let event = event_rx
        .recv()
        .await
        .expect("Expected TerminalError event");
    match event {
        ClusterBridgeEvent::TerminalError {
            session_id,
            message,
        } => {
            assert_eq!(session_id, "pod-term-1");
            assert!(message.contains("No active Kubernetes client"));
        }
        other => panic!("Expected TerminalError, got {other:?}"),
    }
}

#[tokio::test]
async fn test_bridge_disconnect_preserves_local_terminal_sessions() {
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let mut tracker = BridgeTaskTracker::default();

    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::OpenLocalTerminal {
            session_id: "local-1".to_string(),
            shell: None,
            cols: 80,
            rows: 24,
        },
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;

    assert!(tracker.terminals.has_session("local-1"));

    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::DisconnectCluster { cluster_id: None, generation: 1 },
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;

    assert!(
        tracker.terminals.has_session("local-1"),
        "DisconnectCluster must preserve local shell sessions"
    );

    tracker.terminals.close_all();
    drop(event_rx.try_recv());
}

#[tokio::test]
async fn test_bridge_shutdown_closes_all_terminal_sessions() {
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let (event_tx, _event_rx) = mpsc::unbounded_channel();
    let mut tracker = BridgeTaskTracker::default();

    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::OpenLocalTerminal {
            session_id: "local-shutdown".to_string(),
            shell: None,
            cols: 80,
            rows: 24,
        },
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;
    assert!(tracker.terminals.has_session("local-shutdown"));

    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::Shutdown,
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;
    assert!(
        !tracker.terminals.has_session("local-shutdown"),
        "Shutdown must terminate all local and pod terminal sessions"
    );
}

#[tokio::test]
async fn test_bridge_shutdown_stops_active_port_forwards_and_preserves_persisted() {
    use orbit_core::kubernetes::port_forward::{
        PersistedPortForward, add_persisted_port_forward, format_forward_id,
        get_persisted_for_cluster,
    };
    use std::sync::atomic::{AtomicBool, Ordering};

    let _guard = orbit_core::config::TestConfigDirGuard::new("gpui_shutdown_port_forwards");
    let pf = PersistedPortForward {
        id: format_forward_id("default", "Pod", "web", 8080, 80),
        cluster_id: "ctx-shutdown".to_string(),
        namespace: "default".to_string(),
        kind: "Pod".to_string(),
        name: "web".to_string(),
        local_port: 8080,
        remote_port: 80,
    };
    add_persisted_port_forward(pf.clone());

    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let cancelled = Arc::new(AtomicBool::new(false));
    let cancelled_task = Arc::clone(&cancelled);
    let (cancel_tx, mut cancel_rx) = tokio::sync::oneshot::channel::<()>();
    let join_handle = tokio::spawn(async move {
        let _ = (&mut cancel_rx).await;
        cancelled_task.store(true, Ordering::SeqCst);
    });
    {
        let mut w_manager = manager.write().await;
        w_manager
            .port_forward_cancel
            .entry("ctx-shutdown".to_string())
            .or_default()
            .insert(pf.id.clone(), (cancel_tx, join_handle));
    }

    let (event_tx, _event_rx) = mpsc::unbounded_channel();
    let mut tracker = BridgeTaskTracker::default();
    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::Shutdown,
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;

    assert!(
        cancelled.load(Ordering::SeqCst),
        "Shutdown must signal active port forwards to stop"
    );
    assert!(
        manager.read().await.port_forward_cancel.is_empty(),
        "Shutdown must drain active port_forward_cancel map"
    );
    assert_eq!(
        get_persisted_for_cluster("ctx-shutdown"),
        vec![pf],
        "Shutdown must preserve persisted port forwards for next launch"
    );
}

#[test]
fn test_spawn_cluster_bridge_thread_exits_cleanly_on_shutdown_and_channel_drop() {
    fn assert_thread_exits_within(handle: std::thread::JoinHandle<()>, label: &str) {
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let res = handle.join();
            let _ = done_tx.send(res);
        });
        let joined = done_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap_or_else(|err| panic!("{label}: bridge thread did not exit within 5s: {err}"));
        assert!(joined.is_ok(), "{label}: bridge thread panicked");
    }

    // Explicit Shutdown command
    let (bridge, endpoints) = create_cluster_bridge_channels();
    let handle = spawn_cluster_bridge_thread(endpoints).expect("bridge thread should spawn");
    bridge
        .command_tx
        .send(ClusterBridgeCommand::Shutdown)
        .expect("Shutdown command should send");
    assert_thread_exits_within(handle, "explicit Shutdown");

    // Channel drop without explicit Shutdown
    let (bridge, endpoints) = create_cluster_bridge_channels();
    let handle = spawn_cluster_bridge_thread(endpoints).expect("bridge thread should spawn");
    drop(bridge.command_tx);
    assert_thread_exits_within(handle, "command_tx drop");
}

#[tokio::test]
async fn test_bridge_settings_commands_emit_settings_saved_and_failed_with_target() {
    use crate::state::SettingsSaveTarget;

    let guard = orbit_core::config::TestConfigDirGuard::new("gpui_settings_save_events");
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::load())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(
        ClusterBridgeCommand::SaveThemePreset {
            preset: "dracula".to_string(),
        },
        &manager,
        &event_tx,
    )
    .await;
    assert!(matches!(
        event_rx.recv().await,
        Some(ClusterBridgeEvent::SettingsSaved {
            target: SettingsSaveTarget::ThemePreset,
        })
    ));
    assert_eq!(OrbitConfig::load().theme_preset().as_deref(), Some("dracula"));

    handle_bridge_command(
        ClusterBridgeCommand::SaveThemePreset {
            preset: "midnight".to_string(),
        },
        &manager,
        &event_tx,
    )
    .await;
    assert!(matches!(
        event_rx.recv().await,
        Some(ClusterBridgeEvent::SettingsSaved {
            target: SettingsSaveTarget::ThemePreset,
        })
    ));
    assert_eq!(OrbitConfig::load().theme_preset(), None);

    handle_bridge_command(
        ClusterBridgeCommand::SaveThemeMode {
            mode: "light".to_string(),
        },
        &manager,
        &event_tx,
    )
    .await;
    assert!(matches!(
        event_rx.recv().await,
        Some(ClusterBridgeEvent::SettingsSaved {
            target: SettingsSaveTarget::ThemeMode,
        })
    ));

    handle_bridge_command(
        ClusterBridgeCommand::SaveAutoCheckUpdates { enabled: false },
        &manager,
        &event_tx,
    )
    .await;
    assert!(matches!(
        event_rx.recv().await,
        Some(ClusterBridgeEvent::SettingsSaved {
            target: SettingsSaveTarget::AutoCheckUpdates,
        })
    ));

    // Replace config.json with a directory so OrbitConfig::save() fails deterministically.
    let config_file = guard.temp_dir.join("config.json");
    let _ = std::fs::remove_file(&config_file);
    std::fs::create_dir_all(&config_file).expect("create directory at config.json path");

    handle_bridge_command(
        ClusterBridgeCommand::SaveThemeMode {
            mode: "dark".to_string(),
        },
        &manager,
        &event_tx,
    )
    .await;
    match event_rx.recv().await {
        Some(ClusterBridgeEvent::SettingsSaveFailed { target, message }) => {
            assert_eq!(target, SettingsSaveTarget::ThemeMode);
            assert!(!message.trim().is_empty());
        }
        other => panic!("Expected SettingsSaveFailed(ThemeMode), got {other:?}"),
    }

    handle_bridge_command(
        ClusterBridgeCommand::SaveAutoCheckUpdates { enabled: true },
        &manager,
        &event_tx,
    )
    .await;
    match event_rx.recv().await {
        Some(ClusterBridgeEvent::SettingsSaveFailed { target, message }) => {
            assert_eq!(target, SettingsSaveTarget::AutoCheckUpdates);
            assert!(!message.trim().is_empty());
        }
        other => panic!("Expected SettingsSaveFailed(AutoCheckUpdates), got {other:?}"),
    }
}

#[test]
fn test_bulk_workload_action_aggregation_tracks_failed_targets() {
    use crate::state::BulkActionTarget;

    let web = BulkActionTarget {
        kind: None,
        namespace: Some("default".to_string()),
        name: "web".to_string(),
    };
    let api = BulkActionTarget {
        kind: None,
        namespace: Some("default".to_string()),
        name: "api".to_string(),
    };

    let (succeeded, failed, first_error, failed_targets) =
        commands::actions::aggregate_bulk_action_results_with_targets([
            (Some(web.clone()), Ok(())),
            (Some(api.clone()), Err("forbidden".to_string())),
        ]);

    assert_eq!(succeeded, 1);
    assert_eq!(failed, 1);
    assert_eq!(first_error.as_deref(), Some("forbidden"));
    assert_eq!(failed_targets, vec![api]);
}

#[tokio::test]
async fn test_bridge_persists_all_settings_commands_to_config_json() {
    use crate::state::SettingsSaveTarget;
    use orbit_core::config::{NotificationPreferences, ProxySettings};
    use orbit_core::kubernetes::models::ClusterCustomization;
    use std::collections::HashMap;

    let _guard = orbit_core::config::TestConfigDirGuard::new("bridge_all_settings");
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    let mut shortcuts = HashMap::new();
    shortcuts.insert("open_settings".to_string(), "ctrl-shift-s".to_string());

    let commands = vec![
        (
            ClusterBridgeCommand::SaveMaxLogFiles { max_log_files: 25 },
            SettingsSaveTarget::MaxLogFiles,
            false,
        ),
        (
            ClusterBridgeCommand::SaveCustomKubeconfigPaths {
                paths: vec!["/etc/k8s/extra.yaml".to_string()],
            },
            SettingsSaveTarget::CustomKubeconfigPaths,
            true,
        ),
        (
            ClusterBridgeCommand::SaveAutoCheckUpdates { enabled: false },
            SettingsSaveTarget::AutoCheckUpdates,
            false,
        ),
        (
            ClusterBridgeCommand::SaveLaunchOnStartup { enabled: true },
            SettingsSaveTarget::LaunchOnStartup,
            false,
        ),
        (
            ClusterBridgeCommand::SaveCloseToTray { enabled: false },
            SettingsSaveTarget::CloseToTray,
            false,
        ),
        (
            ClusterBridgeCommand::SaveDefaultTerminalShell {
                shell: "/bin/zsh".to_string(),
            },
            SettingsSaveTarget::DefaultTerminalShell,
            false,
        ),
        (
            ClusterBridgeCommand::SaveMonoFontFamily {
                font_family: "JetBrains Mono".to_string(),
            },
            SettingsSaveTarget::MonoFontFamily,
            false,
        ),
        (
            ClusterBridgeCommand::SaveNotificationPreferences {
                preferences: NotificationPreferences {
                    enable_toasts: true,
                    notify_on_success: false,
                    notify_on_error: true,
                    notify_on_updates: false,
                },
            },
            SettingsSaveTarget::NotificationPreferences,
            false,
        ),
        (
            ClusterBridgeCommand::SaveProxySettings {
                settings: ProxySettings {
                    enabled: true,
                    http_proxy: "http://proxy:8080".to_string(),
                    https_proxy: String::new(),
                    no_proxy: "localhost".to_string(),
                },
            },
            SettingsSaveTarget::ProxySettings,
            false,
        ),
        (
            ClusterBridgeCommand::SaveKeyboardShortcuts {
                shortcuts: shortcuts.clone(),
            },
            SettingsSaveTarget::KeyboardShortcuts,
            false,
        ),
        (
            ClusterBridgeCommand::SaveClusterCustomization {
                cluster_id: "prod".to_string(),
                customization: ClusterCustomization {
                    alias: Some("Production".to_string()),
                    ..Default::default()
                },
            },
            SettingsSaveTarget::ClusterCustomization,
            true,
        ),
    ];

    for (cmd, expected_target, expects_contexts_reload) in commands {
        handle_bridge_command(cmd, &manager, &event_tx).await;
        match event_rx.recv().await {
            Some(ClusterBridgeEvent::SettingsSaved { target }) => {
                assert_eq!(target, expected_target);
            }
            other => panic!("Expected SettingsSaved({expected_target:?}), got {other:?}"),
        }
        if expects_contexts_reload {
            match event_rx.recv().await {
                Some(ClusterBridgeEvent::ContextsLoaded { .. }) => {}
                other => panic!("Expected ContextsLoaded after {expected_target:?}, got {other:?}"),
            }
        }
        if expected_target == SettingsSaveTarget::LaunchOnStartup {
            match event_rx.recv().await {
                Some(ClusterBridgeEvent::AutostartStatusUpdated { .. }) => {}
                other => {
                    panic!("Expected AutostartStatusUpdated after LaunchOnStartup, got {other:?}")
                }
            }
        }
    }

    let loaded = OrbitConfig::load_from_dir(&_guard.temp_dir);
    assert_eq!(loaded.max_log_files(), 25);
    assert_eq!(
        loaded.custom_kubeconfig_paths(),
        vec!["/etc/k8s/extra.yaml".to_string()]
    );
    assert!(!loaded.auto_check_updates());
    assert!(loaded.launch_on_startup());
    assert!(!loaded.close_to_tray());
    assert_eq!(
        loaded.default_terminal_shell(),
        Some("/bin/zsh".to_string())
    );
    assert_eq!(
        loaded.mono_font_family(),
        Some("JetBrains Mono".to_string())
    );

    // Clearing monoFontFamily omits it from OrbitConfig
    handle_bridge_command(
        ClusterBridgeCommand::SaveMonoFontFamily {
            font_family: String::new(),
        },
        &manager,
        &event_tx,
    )
    .await;
    match event_rx.recv().await {
        Some(ClusterBridgeEvent::SettingsSaved { target }) => {
            assert_eq!(target, SettingsSaveTarget::MonoFontFamily);
        }
        other => panic!("Expected SettingsSaved(MonoFontFamily), got {other:?}"),
    }
    assert_eq!(
        OrbitConfig::load_from_dir(&_guard.temp_dir).mono_font_family(),
        None
    );
    assert!(!loaded.notification_preferences_typed().notify_on_success);
    assert!(loaded.proxy_settings_typed().enabled);
    assert_eq!(loaded.keyboard_shortcuts(), shortcuts);
    assert_eq!(
        loaded
            .cluster_customizations()
            .get("prod")
            .and_then(|c| c.alias.as_deref()),
        Some("Production")
    );
}

#[tokio::test]
async fn test_save_launch_on_startup_updates_autostart_service_and_rolls_back_on_error() {
    use crate::state::SettingsSaveTarget;
    use orbit_core::autostart::{AutostartService, AutostartTestGuard, InMemoryBackend, RunMode};
    use std::path::PathBuf;

    let _cfg_guard = orbit_core::config::TestConfigDirGuard::new("bridge_autostart_service");
    let backend = Arc::new(InMemoryBackend::new());
    let svc = Arc::new(AutostartService::new(
        backend.clone(),
        RunMode::Production,
        "Orbit".to_string(),
        PathBuf::from(r"C:\Program Files\Orbit\orbit.exe"),
        vec!["--hidden".to_string()],
    ));
    let _auto_guard = AutostartTestGuard::install(svc);

    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    // Success path: registers entry, persists config, emits SettingsSaved + AutostartStatusUpdated
    handle_bridge_command(
        ClusterBridgeCommand::SaveLaunchOnStartup { enabled: true },
        &manager,
        &event_tx,
    )
    .await;
    assert!(matches!(
        event_rx.recv().await,
        Some(ClusterBridgeEvent::SettingsSaved {
            target: SettingsSaveTarget::LaunchOnStartup
        })
    ));
    match event_rx.recv().await {
        Some(ClusterBridgeEvent::AutostartStatusUpdated { status }) => {
            assert!(status.registered);
        }
        other => panic!("Expected AutostartStatusUpdated, got {other:?}"),
    }
    assert!(OrbitConfig::load_from_dir(&_cfg_guard.temp_dir).launch_on_startup());

    // Error path: backend failure emits SettingsSaveFailed and does NOT overwrite config.json
    backend.set_fail_on_write(Some("simulated registry denied".to_string()));
    handle_bridge_command(
        ClusterBridgeCommand::SaveLaunchOnStartup { enabled: false },
        &manager,
        &event_tx,
    )
    .await;
    match event_rx.recv().await {
        Some(ClusterBridgeEvent::SettingsSaveFailed { target, message }) => {
            assert_eq!(target, SettingsSaveTarget::LaunchOnStartup);
            assert!(message.contains("simulated registry denied"));
        }
        other => panic!("Expected SettingsSaveFailed(LaunchOnStartup), got {other:?}"),
    }
    assert!(OrbitConfig::load_from_dir(&_cfg_guard.temp_dir).launch_on_startup());
}

#[tokio::test]
async fn test_save_max_log_files_triggers_immediate_log_cleanup() {
    use crate::state::SettingsSaveTarget;

    let _cfg_guard = orbit_core::config::TestConfigDirGuard::new("bridge_log_cleanup");
    let logs_dir = _cfg_guard.temp_dir.join("logs");
    std::fs::create_dir_all(&logs_dir).unwrap();
    std::fs::write(logs_dir.join("orbit.log"), "active\n").unwrap();
    for day in 1..=5 {
        std::fs::write(
            logs_dir.join(format!("orbit.log.2026-12-0{day}")),
            format!("day {day}\n"),
        )
        .unwrap();
    }

    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(
        ClusterBridgeCommand::SaveMaxLogFiles { max_log_files: 3 },
        &manager,
        &event_tx,
    )
    .await;
    assert!(matches!(
        event_rx.recv().await,
        Some(ClusterBridgeEvent::SettingsSaved {
            target: SettingsSaveTarget::MaxLogFiles
        })
    ));

    let summary = orbit_core::logger::inspect_log_retention(&logs_dir);
    assert_eq!(summary.total_files, 3);
}

#[tokio::test]
async fn test_start_log_stream_rejects_mismatched_active_context() {
    let cfg = kube::Config::from_custom_kubeconfig(
        sample_kubeconfig(),
        &kube::config::KubeConfigOptions {
            context: Some("dev-ctx".to_string()),
            ..Default::default()
        },
    )
    .await
    .expect("kube config");
    let client = kube::Client::try_from(cfg).expect("dummy client");
    let mut mgr = KubeManager::new_empty(OrbitConfig::default());
    mgr.register_pooled_connection(
        "cluster-b".to_string(),
        client,
        &orbit_core::kubernetes::manager::ClusterSwitchOutcome {
            context_name: "cluster-b".to_string(),
            healthy: true,
            k8s_version: Some("v1.31.0".to_string()),
            error_message: None,
        },
        true,
    );

    let manager = Arc::new(RwLock::new(mgr));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    handle_bridge_command(
        ClusterBridgeCommand::StartLogStream {
            cluster_id: "cluster-a".to_string(),
            stream_id: 7,
            namespace: "default".to_string(),
            workload_kind: "Pod".to_string(),
            workload_name: "web".to_string(),
            pod_filter: None,
            container_filter: None,
            tail_lines: 100,
            since_seconds: None,
            previous: false,
            include_unavailable_pods: false,
        },
        &manager,
        &event_tx,
    )
    .await;

    let first = event_rx.recv().await.expect("status event");
    assert!(matches!(
        first,
        ClusterBridgeEvent::LogStreamStatus {
            cluster_id,
            stream_id: 7,
            is_error: true,
            ..
        } if cluster_id == "cluster-a"
    ));
    let second = event_rx.recv().await.expect("ended event");
    assert!(matches!(
        second,
        ClusterBridgeEvent::LogStreamEnded {
            cluster_id,
            stream_id: 7,
        } if cluster_id == "cluster-a"
    ));
}

#[tokio::test]
async fn test_save_custom_kubeconfig_paths_reloads_clusters() {
    let _cfg_guard = orbit_core::config::TestConfigDirGuard::new("bridge_reload_kubeconfigs");
    let kc_path = _cfg_guard.temp_dir.join("extra.yaml");
    std::fs::write(
        &kc_path,
        r#"
apiVersion: v1
kind: Config
clusters:
- name: extra-cluster
  cluster:
    server: https://extra.example.com:6443
contexts:
- name: extra-ctx
  context:
    cluster: extra-cluster
    user: extra-user
users:
- name: extra-user
  user: {}
"#,
    )
    .expect("write extra kubeconfig");

    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(
        ClusterBridgeCommand::SaveCustomKubeconfigPaths {
            paths: vec![kc_path.to_string_lossy().to_string()],
        },
        &manager,
        &event_tx,
    )
    .await;

    let _saved = event_rx.recv().await.expect("SettingsSaved");
    let loaded = event_rx.recv().await.expect("ContextsLoaded");
    match loaded {
        ClusterBridgeEvent::ContextsLoaded { clusters, .. } => {
            assert!(
                clusters.iter().any(|c| c.name == "extra-ctx"),
                "expected extra-ctx after reloading kubeconfigs, got {clusters:?}"
            );
        }
        other => panic!("expected ContextsLoaded, got {other:?}"),
    }
}

fn sample_watch_pod(name: &str, namespace: &str, status: &str) -> orbit_core::kubernetes::models::PodInfo {
    orbit_core::kubernetes::models::PodInfo {
        name: name.to_string(),
        namespace: namespace.to_string(),
        status: status.to_string(),
        age: "1m".to_string(),
        cpu: None,
        memory: None,
        cpu_cores: None,
        memory_bytes: None,
        cpu_pct: None,
        memory_pct: None,
        node: None,
        restarts: 0,
        images: Vec::new(),
        labels: Default::default(),
        annotations: Default::default(),
        ip: None,
        node_ip: None,
        controlled_by: None,
        qos_class: None,
        containers: Vec::new(),
    }
}

fn sample_watch_policy(name: &str, kind: &str) -> orbit_core::kubernetes::models::PolicyInfo {
    orbit_core::kubernetes::models::PolicyInfo {
        uid: format!("uid-{name}"),
        name: name.to_string(),
        r#type: kind.to_string(),
        scope: "Namespaced".to_string(),
        namespace: "default".to_string(),
        status: "Active".to_string(),
        mode: "Enforce".to_string(),
        violations: 0,
        last_updated: "2026-01-01T00:00:00Z".to_string(),
        description: String::new(),
        rules: String::new(),
        kind: kind.to_string(),
    }
}

#[tokio::test]
async fn test_forward_watch_payloads_coalesces_burst_deltas_per_window() {
    use orbit_core::kubernetes::watchers::{WatchAction, WatchItem, WatchUpdate};

    let (watch_tx, watch_rx) = mpsc::channel(WATCH_CHANNEL_CAPACITY);
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let (_cancel_tx, cancel_rx) = watch::channel(false);

    let fwd = tokio::spawn(forward_watch_payloads(
        "ctx-a".to_string(),
        3,
        watch_rx,
        event_tx,
        cancel_rx,
        Duration::from_millis(80),
    ));

    for i in 0..10 {
        let pod = if i % 2 == 0 {
            sample_watch_pod("pod-a", "default", &format!("Phase-{i}"))
        } else {
            sample_watch_pod("pod-b", "default", &format!("Phase-{i}"))
        };
        let key = format!("default/{}", pod.name);
        watch_tx
            .send(ResourceWatchPayload::Pods(WatchUpdate::Delta(vec![
                WatchItem {
                    key,
                    action: WatchAction::Applied,
                    item: pod,
                },
            ])))
            .await
            .expect("send delta");
    }

    let ev = tokio::time::timeout(Duration::from_secs(1), event_rx.recv())
        .await
        .expect("timed out waiting for coalesced pods batch")
        .expect("expected ResourceWatchUpdated");

    match ev {
        ClusterBridgeEvent::ResourceWatchUpdated {
            cluster_id,
            generation,
            payload: ResourceWatchPayload::Pods(WatchUpdate::Delta(items)),
        } => {
            assert_eq!(cluster_id, "ctx-a");
            assert_eq!(generation, 3);
            assert_eq!(items.len(), 2);
            assert_eq!(items[0].key, "default/pod-a");
            assert_eq!(items[0].item.status, "Phase-8");
            assert_eq!(items[1].key, "default/pod-b");
            assert_eq!(items[1].item.status, "Phase-9");
        }
        other => panic!("expected coalesced Pods Delta, got {other:?}"),
    }

    assert!(
        tokio::time::timeout(Duration::from_millis(120), event_rx.recv())
            .await
            .is_err(),
        "expected exactly one emitted event for the burst window"
    );

    drop(watch_tx);
    let _ = fwd.await;
}

#[tokio::test]
async fn test_forward_watch_payloads_reset_supersedes_pending_and_applies_later_delta() {
    use orbit_core::kubernetes::watchers::{WatchAction, WatchItem, WatchUpdate};

    let (watch_tx, watch_rx) = mpsc::channel(WATCH_CHANNEL_CAPACITY);
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let (_cancel_tx, cancel_rx) = watch::channel(false);

    let fwd = tokio::spawn(forward_watch_payloads(
        "ctx-a".to_string(),
        1,
        watch_rx,
        event_tx,
        cancel_rx,
        Duration::from_millis(80),
    ));

    // Pending delta before Reset must be superseded.
    watch_tx
        .send(ResourceWatchPayload::Pods(WatchUpdate::Delta(vec![
            WatchItem {
                key: "default/stale".to_string(),
                action: WatchAction::Applied,
                item: sample_watch_pod("stale", "default", "Pending"),
            },
        ])))
        .await
        .expect("send stale delta");

    // Reset replaces snapshot.
    watch_tx
        .send(ResourceWatchPayload::Pods(WatchUpdate::Reset(vec![
            (
                "default/keep".to_string(),
                sample_watch_pod("keep", "default", "Pending"),
            ),
            (
                "default/drop-me".to_string(),
                sample_watch_pod("drop-me", "default", "Running"),
            ),
        ])))
        .await
        .expect("send reset");

    // Subsequent delta updates keep, adds new-pod, and deletes drop-me.
    watch_tx
        .send(ResourceWatchPayload::Pods(WatchUpdate::Delta(vec![
            WatchItem {
                key: "default/keep".to_string(),
                action: WatchAction::Applied,
                item: sample_watch_pod("keep", "default", "Running"),
            },
            WatchItem {
                key: "default/drop-me".to_string(),
                action: WatchAction::Deleted,
                item: sample_watch_pod("drop-me", "default", "Terminating"),
            },
            WatchItem {
                key: "default/new-pod".to_string(),
                action: WatchAction::Applied,
                item: sample_watch_pod("new-pod", "default", "Running"),
            },
        ])))
        .await
        .expect("send post-reset delta");

    let ev = tokio::time::timeout(Duration::from_secs(1), event_rx.recv())
        .await
        .expect("timed out waiting for coalesced reset")
        .expect("expected ResourceWatchUpdated");

    match ev {
        ClusterBridgeEvent::ResourceWatchUpdated {
            payload: ResourceWatchPayload::Pods(WatchUpdate::Reset(snapshot)),
            ..
        } => {
            let summary: Vec<(&str, &str)> = snapshot
                .iter()
                .map(|(k, p)| (k.as_str(), p.status.as_str()))
                .collect();
            assert_eq!(
                summary,
                vec![("default/keep", "Running"), ("default/new-pod", "Running")]
            );
        }
        other => panic!("expected coalesced Pods Reset, got {other:?}"),
    }

    drop(watch_tx);
    let _ = fwd.await;
}

#[tokio::test]
async fn test_forward_watch_payloads_keeps_prefixed_slots_separate() {
    use orbit_core::kubernetes::watchers::{WatchAction, WatchItem, WatchUpdate};

    let (watch_tx, watch_rx) = mpsc::channel(WATCH_CHANNEL_CAPACITY);
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let (_cancel_tx, cancel_rx) = watch::channel(false);

    let fwd = tokio::spawn(forward_watch_payloads(
        "ctx-a".to_string(),
        2,
        watch_rx,
        event_tx,
        cancel_rx,
        Duration::from_millis(80),
    ));

    watch_tx
        .send(ResourceWatchPayload::SecurityOverview {
            prefix: "NetworkPolicy",
            update: WatchUpdate::Delta(vec![WatchItem {
                key: "NetworkPolicy:default/np-1".to_string(),
                action: WatchAction::Applied,
                item: sample_watch_policy("np-1", "NetworkPolicy"),
            }]),
        })
        .await
        .expect("send netpol");

    watch_tx
        .send(ResourceWatchPayload::SecurityOverview {
            prefix: "ResourceQuota",
            update: WatchUpdate::Delta(vec![WatchItem {
                key: "ResourceQuota:default/rq-1".to_string(),
                action: WatchAction::Applied,
                item: sample_watch_policy("rq-1", "ResourceQuota"),
            }]),
        })
        .await
        .expect("send quota");

    let ev1 = tokio::time::timeout(Duration::from_secs(1), event_rx.recv())
        .await
        .expect("timed out ev1")
        .expect("expected ev1");
    let ev2 = tokio::time::timeout(Duration::from_secs(1), event_rx.recv())
        .await
        .expect("timed out ev2")
        .expect("expected ev2");

    assert!(matches!(
        ev1,
        ClusterBridgeEvent::ResourceWatchUpdated {
            payload: ResourceWatchPayload::SecurityOverview { prefix: "NetworkPolicy", .. },
            ..
        }
    ));
    assert!(matches!(
        ev2,
        ClusterBridgeEvent::ResourceWatchUpdated {
            payload: ResourceWatchPayload::SecurityOverview { prefix: "ResourceQuota", .. },
            ..
        }
    ));

    drop(watch_tx);
    let _ = fwd.await;
}

#[tokio::test]
async fn test_forward_watch_payloads_flushes_pending_on_channel_close_and_drops_on_cancel() {
    use orbit_core::kubernetes::watchers::{WatchAction, WatchItem, WatchUpdate};

    // Case 1: channel close flushes pending payload immediately.
    let (watch_tx, watch_rx) = mpsc::channel(WATCH_CHANNEL_CAPACITY);
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let (_cancel_tx, cancel_rx) = watch::channel(false);

    let fwd = tokio::spawn(forward_watch_payloads(
        "ctx-a".to_string(),
        4,
        watch_rx,
        event_tx,
        cancel_rx,
        Duration::from_secs(10),
    ));

    watch_tx
        .send(ResourceWatchPayload::Pods(WatchUpdate::Delta(vec![
            WatchItem {
                key: "default/final".to_string(),
                action: WatchAction::Applied,
                item: sample_watch_pod("final", "default", "Succeeded"),
            },
        ])))
        .await
        .expect("send final");
    drop(watch_tx);

    let ev = tokio::time::timeout(Duration::from_millis(200), event_rx.recv())
        .await
        .expect("should flush pending payload on channel close")
        .expect("expected payload");
    assert!(matches!(
        ev,
        ClusterBridgeEvent::ResourceWatchUpdated {
            payload: ResourceWatchPayload::Pods(WatchUpdate::Delta(ref items)),
            ..
        } if items.len() == 1 && items[0].key == "default/final"
    ));
    let _ = fwd.await;

    // Case 2: cancel drops pending payload without emitting.
    let (watch_tx, watch_rx) = mpsc::channel(WATCH_CHANNEL_CAPACITY);
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let (cancel_tx, cancel_rx) = watch::channel(false);

    let fwd = tokio::spawn(forward_watch_payloads(
        "ctx-a".to_string(),
        5,
        watch_rx,
        event_tx,
        cancel_rx,
        Duration::from_secs(10),
    ));

    watch_tx
        .send(ResourceWatchPayload::Pods(WatchUpdate::Delta(vec![
            WatchItem {
                key: "default/stale".to_string(),
                action: WatchAction::Applied,
                item: sample_watch_pod("stale", "default", "Pending"),
            },
        ])))
        .await
        .expect("send stale");
    tokio::task::yield_now().await;
    let _ = cancel_tx.send(true);
    let _ = fwd.await;

    assert!(
        event_rx.try_recv().is_err(),
        "cancelled session must drop pending payloads without emitting"
    );
}

#[tokio::test]
async fn test_forward_watch_payloads_coalesces_pod_metrics_latest_wins() {
    use orbit_core::kubernetes::models::PodMetricItem;

    let (watch_tx, watch_rx) = mpsc::channel(WATCH_CHANNEL_CAPACITY);
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let (_cancel_tx, cancel_rx) = watch::channel(false);

    let fwd = tokio::spawn(forward_watch_payloads(
        "ctx-a".to_string(),
        6,
        watch_rx,
        event_tx,
        cancel_rx,
        Duration::from_millis(80),
    ));

    watch_tx
        .send(ResourceWatchPayload::PodMetrics(vec![PodMetricItem {
            name: "pod-a".to_string(),
            namespace: "default".to_string(),
            cpu: "10m".to_string(),
            memory: "32Mi".to_string(),
            cpu_cores: Some(0.01),
            memory_bytes: Some(32.0 * 1024.0 * 1024.0),
        }]))
        .await
        .expect("send metrics 1");

    watch_tx
        .send(ResourceWatchPayload::PodMetrics(vec![PodMetricItem {
            name: "pod-a".to_string(),
            namespace: "default".to_string(),
            cpu: "250m".to_string(),
            memory: "128Mi".to_string(),
            cpu_cores: Some(0.25),
            memory_bytes: Some(128.0 * 1024.0 * 1024.0),
        }]))
        .await
        .expect("send metrics 2");

    let ev = tokio::time::timeout(Duration::from_secs(1), event_rx.recv())
        .await
        .expect("timed out waiting for coalesced metrics")
        .expect("expected ResourceWatchUpdated");

    match ev {
        ClusterBridgeEvent::ResourceWatchUpdated {
            payload: ResourceWatchPayload::PodMetrics(items),
            ..
        } => {
            assert_eq!(items.len(), 1);
            assert_eq!(items[0].cpu, "250m");
            assert_eq!(items[0].memory, "128Mi");
        }
        other => panic!("expected coalesced PodMetrics, got {other:?}"),
    }

    assert!(
        tokio::time::timeout(Duration::from_millis(120), event_rx.recv())
            .await
            .is_err(),
        "expected only latest PodMetrics batch to be emitted"
    );

    drop(watch_tx);
    let _ = fwd.await;
}

#[tokio::test]
async fn test_forward_watch_payloads_flushes_under_sustained_stream() {
    use orbit_core::kubernetes::watchers::{WatchAction, WatchItem, WatchUpdate};

    let (watch_tx, watch_rx) = mpsc::channel(WATCH_CHANNEL_CAPACITY);
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let (cancel_tx, cancel_rx) = watch::channel(false);

    let fwd = tokio::spawn(forward_watch_payloads(
        "ctx-sustained".to_string(),
        7,
        watch_rx,
        event_tx,
        cancel_rx,
        Duration::from_millis(40),
    ));

    let producer_cancel = cancel_tx.subscribe();
    let producer = tokio::spawn(async move {
        let mut seq = 0u64;
        loop {
            if *producer_cancel.borrow() {
                break;
            }
            let payload = ResourceWatchPayload::Pods(WatchUpdate::Delta(vec![WatchItem {
                key: "default/hot-pod".to_string(),
                action: WatchAction::Applied,
                item: sample_watch_pod("hot-pod", "default", &format!("Phase-{seq}")),
            }]));
            if watch_tx.send(payload).await.is_err() {
                break;
            }
            seq += 1;
            tokio::task::yield_now().await;
        }
    });

    let ev = tokio::time::timeout(Duration::from_millis(300), event_rx.recv())
        .await
        .expect("flush tick must not starve under sustained watch traffic")
        .expect("expected coalesced event");
    assert!(matches!(
        ev,
        ClusterBridgeEvent::ResourceWatchUpdated {
            cluster_id,
            generation: 7,
            payload: ResourceWatchPayload::Pods(WatchUpdate::Delta(_)),
        } if cluster_id == "ctx-sustained"
    ));

    let _ = cancel_tx.send(true);
    let _ = producer.await;
    let _ = fwd.await;
}

#[tokio::test]
async fn test_rollout_bridge_commands_mutation_id_and_missing_client_errors() {
    let load_cmd = ClusterBridgeCommand::LoadRolloutHistory {
        cluster_id: "missing-ctx".to_string(),
        generation: 3,
        kind: "Deployment".to_string(),
        namespace: "prod".to_string(),
        name: "api".to_string(),
    };
    assert_eq!(load_cmd.mutation_cluster_id(), None);

    let pause_cmd = ClusterBridgeCommand::SetDeploymentPaused {
        cluster_id: "missing-ctx".to_string(),
        namespace: "prod".to_string(),
        name: "api".to_string(),
        paused: true,
    };
    assert_eq!(pause_cmd.mutation_cluster_id(), Some("missing-ctx"));

    let rollback_cmd = ClusterBridgeCommand::RollbackWorkload {
        cluster_id: "missing-ctx".to_string(),
        kind: "Deployment".to_string(),
        namespace: "prod".to_string(),
        name: "api".to_string(),
        revision: 2,
        rollback_patch: serde_json::json!({}),
        change_cause: None,
    };
    assert_eq!(rollback_cmd.mutation_cluster_id(), Some("missing-ctx"));

    let manager = Arc::new(RwLock::new(KubeManager::new().await));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(load_cmd, &manager, &event_tx).await;
    match event_rx.recv().await.expect("expected load failed event") {
        ClusterBridgeEvent::RolloutHistoryLoadFailed {
            cluster_id,
            generation,
            kind,
            namespace,
            name,
            message,
        } => {
            assert_eq!(cluster_id, "missing-ctx");
            assert_eq!(generation, 3);
            assert_eq!(kind, "Deployment");
            assert_eq!(namespace, "prod");
            assert_eq!(name, "api");
            assert!(message.contains("No active Kubernetes client"));
        }
        other => panic!("Expected RolloutHistoryLoadFailed, got {other:?}"),
    }

    handle_bridge_command(pause_cmd, &manager, &event_tx).await;
    match event_rx.recv().await.expect("expected pause failed event") {
        ClusterBridgeEvent::WorkloadActionFailed {
            action, message, ..
        } => {
            assert_eq!(action, WorkloadActionKind::PauseRollout);
            assert!(message.contains("No active Kubernetes client"));
        }
        other => panic!("Expected WorkloadActionFailed(PauseRollout), got {other:?}"),
    }

    handle_bridge_command(rollback_cmd, &manager, &event_tx).await;
    match event_rx.recv().await.expect("expected rollback failed event") {
        ClusterBridgeEvent::WorkloadActionFailed {
            action, message, ..
        } => {
            assert_eq!(action, WorkloadActionKind::Rollback);
            assert!(message.contains("No active Kubernetes client"));
        }
        other => panic!("Expected WorkloadActionFailed(Rollback), got {other:?}"),
    }
}

#[test]
fn test_node_maintenance_commands_safe_mode_mutation_classification() {
    let cordon = ClusterBridgeCommand::CordonNode {
        cluster_id: "prod".to_string(),
        name: "worker-1".to_string(),
    };
    let uncordon = ClusterBridgeCommand::UncordonNode {
        cluster_id: "prod".to_string(),
        name: "worker-1".to_string(),
    };
    let drain = ClusterBridgeCommand::DrainNode {
        cluster_id: "prod".to_string(),
        drain_id: 1,
        name: "worker-1".to_string(),
        options: orbit_core::kubernetes::nodes::NodeDrainOptions::default(),
    };
    let cancel_drain = ClusterBridgeCommand::CancelNodeDrain { drain_id: 1 };

    assert_eq!(cordon.mutation_cluster_id(), Some("prod"));
    assert!(cordon.is_cluster_mutation());
    assert_eq!(uncordon.mutation_cluster_id(), Some("prod"));
    assert!(uncordon.is_cluster_mutation());
    assert_eq!(drain.mutation_cluster_id(), Some("prod"));
    assert!(drain.is_cluster_mutation());
    assert_eq!(cancel_drain.mutation_cluster_id(), None);
    assert!(!cancel_drain.is_cluster_mutation());
}

#[test]
fn test_bridge_task_tracker_registers_and_cancels_active_drain() {
    let mut tracker = BridgeTaskTracker::default();
    let rx1 = tracker.register_drain_for_cluster("ctx-a", 10);
    let rx2 = tracker.register_drain_for_cluster("ctx-a", 20);
    assert!(!*rx1.borrow());
    assert!(!*rx2.borrow());

    assert!(tracker.cancel_drain(10));
    assert!(*rx1.borrow());
    assert!(!*rx2.borrow());
    assert!(!tracker.cancel_drain(999));

    tracker.cancel_all();
    assert!(*rx2.borrow());
}

#[tokio::test]
async fn test_node_maintenance_commands_without_active_client_emit_failures() {
    let manager = Arc::new(RwLock::new(KubeManager::new_empty(OrbitConfig::default())));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();

    handle_bridge_command(
        ClusterBridgeCommand::CordonNode {
            cluster_id: "missing-ctx".to_string(),
            name: "worker-1".to_string(),
        },
        &manager,
        &event_tx,
    )
    .await;
    match event_rx.recv().await.expect("cordon failure expected") {
        ClusterBridgeEvent::WorkloadActionFailed {
            action,
            kind,
            name,
            message,
            ..
        } => {
            assert_eq!(action, WorkloadActionKind::CordonNode);
            assert_eq!(kind, "Node");
            assert_eq!(name, "worker-1");
            assert!(message.contains("No active Kubernetes client"));
        }
        other => panic!("Expected WorkloadActionFailed(CordonNode), got {other:?}"),
    }

    handle_bridge_command(
        ClusterBridgeCommand::UncordonNode {
            cluster_id: "missing-ctx".to_string(),
            name: "worker-1".to_string(),
        },
        &manager,
        &event_tx,
    )
    .await;
    match event_rx.recv().await.expect("uncordon failure expected") {
        ClusterBridgeEvent::WorkloadActionFailed { action, .. } => {
            assert_eq!(action, WorkloadActionKind::UncordonNode);
        }
        other => panic!("Expected WorkloadActionFailed(UncordonNode), got {other:?}"),
    }

    handle_bridge_command(
        ClusterBridgeCommand::DrainNode {
            cluster_id: "missing-ctx".to_string(),
            drain_id: 42,
            name: "worker-1".to_string(),
            options: orbit_core::kubernetes::nodes::NodeDrainOptions::default(),
        },
        &manager,
        &event_tx,
    )
    .await;
    match event_rx.recv().await.expect("drain finished expected") {
        ClusterBridgeEvent::NodeDrainFinished {
            drain_id, report, ..
        } => {
            assert_eq!(drain_id, 42);
            assert_eq!(report.node_name, "worker-1");
            assert!(!report.cordoned);
            assert!(report.error.as_deref().unwrap_or_default().contains("No active Kubernetes client"));
        }
        other => panic!("Expected NodeDrainFinished, got {other:?}"),
    }
}

fn live_sync_env_lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

struct LiveSyncEnvGuard(Option<std::ffi::OsString>);

impl LiveSyncEnvGuard {
    fn set(key: &str, value: &std::ffi::OsStr) -> Self {
        let prev = std::env::var_os(key);
        // SAFETY: serialized by live_sync_env_lock() in these tests.
        unsafe {
            std::env::set_var(key, value);
        }
        Self(prev)
    }
}

impl Drop for LiveSyncEnvGuard {
    fn drop(&mut self) {
        // SAFETY: serialized by live_sync_env_lock() in these tests.
        unsafe {
            match &self.0 {
                Some(prev) => std::env::set_var("KUBECONFIG", prev),
                None => std::env::remove_var("KUBECONFIG"),
            }
        }
    }
}

fn live_sync_temp_dir(label: &str) -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "orbit_bridge_live_{label}_{}_{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn live_sync_kubeconfig_yaml(entries: &[(&str, &str, &str)]) -> String {
    let mut out = String::from("apiVersion: v1\nkind: Config\nclusters:\n");
    for (name, server, _) in entries {
        out.push_str(&format!(
            "- name: {name}-cl\n  cluster:\n    server: {server}\n"
        ));
    }
    out.push_str("users:\n");
    for (name, _, token) in entries {
        out.push_str(&format!("- name: {name}-usr\n  user:\n    token: {token}\n"));
    }
    out.push_str("contexts:\n");
    for (name, _, _) in entries {
        out.push_str(&format!(
            "- name: {name}\n  context:\n    cluster: {name}-cl\n    user: {name}-usr\n"
        ));
    }
    out
}

#[tokio::test]
async fn test_handle_kubeconfig_file_change_emits_live_sync_on_context_add_and_ignores_transient_error()
{
    let _lock = live_sync_env_lock().lock().await;
    let temp_dir = live_sync_temp_dir("add");
    let cfg_path = temp_dir.join("config.yaml");
    std::fs::write(
        &cfg_path,
        live_sync_kubeconfig_yaml(&[("ctx-a", "https://127.0.0.1:6441", "tok-1")]),
    )
    .expect("write initial kubeconfig");
    let _env_guard = LiveSyncEnvGuard::set("KUBECONFIG", cfg_path.as_os_str());

    let mut mgr = KubeManager::new_empty(OrbitConfig::default());
    mgr.reload_kubeconfigs();
    let manager = Arc::new(RwLock::new(mgr));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let mut tracker = BridgeTaskTracker::default();

    // Unchanged file emits nothing.
    handle_kubeconfig_file_change(&manager, &event_tx, &mut tracker).await;
    assert!(event_rx.try_recv().is_err());

    // Malformed YAML emits nothing and preserves valid clusters.
    std::fs::write(&cfg_path, "invalid: [yaml").expect("write malformed yaml");
    handle_kubeconfig_file_change(&manager, &event_tx, &mut tracker).await;
    assert!(event_rx.try_recv().is_err());
    assert_eq!(manager.read().await.get_clusters().len(), 1);

    // Adding ctx-b emits KubeconfigLiveSynced with both clusters.
    std::fs::write(
        &cfg_path,
        live_sync_kubeconfig_yaml(&[
            ("ctx-a", "https://127.0.0.1:6441", "tok-1"),
            ("ctx-b", "https://127.0.0.1:6442", "tok-2"),
        ]),
    )
    .expect("write updated kubeconfig");
    handle_kubeconfig_file_change(&manager, &event_tx, &mut tracker).await;
    match event_rx.recv().await.expect("expected live sync event") {
        ClusterBridgeEvent::KubeconfigLiveSynced {
            clusters,
            active_refresh,
            active_context_removed,
            clear_kubeconfig_error,
            ..
        } => {
            assert_eq!(clusters.len(), 2);
            assert!(active_refresh.is_none());
            assert!(!active_context_removed);
            assert!(clear_kubeconfig_error);
        }
        other => panic!("Expected KubeconfigLiveSynced, got {other:?}"),
    }

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn test_handle_kubeconfig_file_change_refreshes_active_client_without_closing_terminals_or_port_forwards()
{
    let _lock = live_sync_env_lock().lock().await;
    let temp_dir = live_sync_temp_dir("refresh");
    let cfg_path = temp_dir.join("config.yaml");
    std::fs::write(
        &cfg_path,
        live_sync_kubeconfig_yaml(&[("ctx-a", "https://127.0.0.1:1", "tok-1")]),
    )
    .expect("write initial kubeconfig");
    let _env_guard = LiveSyncEnvGuard::set("KUBECONFIG", cfg_path.as_os_str());

    let mut mgr = KubeManager::new_empty(OrbitConfig::default());
    mgr.reload_kubeconfigs();
    mgr.active_context = Some("ctx-a".to_string());
    let (pf_tx, pf_rx) = tokio::sync::oneshot::channel::<()>();
    let pf_handle = tokio::spawn(async move {
        let _ = pf_rx.await;
    });
    mgr.port_forward_cancel
        .entry("ctx-a".to_string())
        .or_default()
        .insert("pf-1".to_string(), (pf_tx, pf_handle));

    let manager = Arc::new(RwLock::new(mgr));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let mut tracker = BridgeTaskTracker::default();
    let (watch_tx, watch_rx) = tokio::sync::watch::channel(false);
    tracker.resource_watchers.sync(
        "ctx-a",
        1,
        &[crate::state::WatchResourceKind::Pods],
        |_| ActiveResourceWatcher::new(watch_tx.clone(), Vec::new()),
    );

    // Rotate active context token.
    std::fs::write(
        &cfg_path,
        live_sync_kubeconfig_yaml(&[("ctx-a", "https://127.0.0.1:1", "tok-rotated")]),
    )
    .expect("write rotated token");
    handle_kubeconfig_file_change(&manager, &event_tx, &mut tracker).await;

    assert!(*watch_rx.borrow(), "resource watchers must be cancelled to re-sync");
    assert!(manager.read().await.has_active_port_forwards("ctx-a"));

    match event_rx.recv().await.expect("expected live sync event") {
        ClusterBridgeEvent::KubeconfigLiveSynced {
            active_context_name,
            active_refresh,
            active_context_removed,
            ..
        } => {
            assert_eq!(active_context_name.as_deref(), Some("ctx-a"));
            assert!(active_refresh.is_some());
            assert!(!active_context_removed);
        }
        other => panic!("Expected KubeconfigLiveSynced, got {other:?}"),
    }

    manager.write().await.cancel_active_tasks();
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn test_handle_kubeconfig_file_change_marks_active_context_removed_without_disconnecting() {
    let _lock = live_sync_env_lock().lock().await;
    let temp_dir = live_sync_temp_dir("removed");
    let cfg_path = temp_dir.join("config.yaml");
    std::fs::write(
        &cfg_path,
        live_sync_kubeconfig_yaml(&[
            ("ctx-a", "https://127.0.0.1:6441", "tok-1"),
            ("ctx-b", "https://127.0.0.1:6442", "tok-2"),
        ]),
    )
    .expect("write initial kubeconfig");
    let _env_guard = LiveSyncEnvGuard::set("KUBECONFIG", cfg_path.as_os_str());

    let mut mgr = KubeManager::new_empty(OrbitConfig::default());
    mgr.reload_kubeconfigs();
    mgr.active_context = Some("ctx-a".to_string());
    let manager = Arc::new(RwLock::new(mgr));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let mut tracker = BridgeTaskTracker::default();

    std::fs::write(
        &cfg_path,
        live_sync_kubeconfig_yaml(&[("ctx-b", "https://127.0.0.1:6442", "tok-2")]),
    )
    .expect("write kubeconfig removing active ctx-a");
    handle_kubeconfig_file_change(&manager, &event_tx, &mut tracker).await;

    assert_eq!(manager.read().await.active_context.as_deref(), Some("ctx-a"));
    match event_rx.recv().await.expect("expected live sync event") {
        ClusterBridgeEvent::KubeconfigLiveSynced {
            clusters,
            active_context_name,
            active_refresh,
            active_context_removed,
            ..
        } => {
            assert_eq!(clusters.len(), 1);
            assert_eq!(clusters[0].id, "ctx-b");
            assert_eq!(active_context_name.as_deref(), Some("ctx-a"));
            assert!(active_refresh.is_none());
            assert!(active_context_removed);
        }
        other => panic!("Expected KubeconfigLiveSynced, got {other:?}"),
    }

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn test_watcher_registry_keeps_multiple_clusters_live_and_stops_individually() {
    let mut registry = ResourceWatcherRegistry::default();
    let (tx_a, rx_a) = tokio::sync::watch::channel(false);
    let (tx_b, rx_b) = tokio::sync::watch::channel(false);

    registry.sync(
        "ctx-a",
        1,
        &[WatchResourceKind::Pods],
        |_| ActiveResourceWatcher::new(tx_a.clone(), Vec::new()),
    );
    registry.sync(
        "ctx-b",
        2,
        &[WatchResourceKind::Deployments],
        |_| ActiveResourceWatcher::new(tx_b.clone(), Vec::new()),
    );

    assert_eq!(registry.active_count_for_cluster("ctx-a"), 1);
    assert_eq!(registry.active_count_for_cluster("ctx-b"), 1);
    assert!(registry.is_active_for_cluster("ctx-a", WatchResourceKind::Pods));
    assert!(registry.is_active_for_cluster("ctx-b", WatchResourceKind::Deployments));

    registry.stop_cluster("ctx-a");
    assert!(*rx_a.borrow(), "ctx-a watcher must be stopped");
    assert!(!*rx_b.borrow(), "ctx-b watcher must remain live");
    assert_eq!(registry.active_count_for_cluster("ctx-a"), 0);
    assert_eq!(registry.active_count_for_cluster("ctx-b"), 1);

    registry.stop_all();
    assert!(*rx_b.borrow());
}

#[tokio::test]
async fn test_log_stream_registry_stops_only_target_cluster() {
    let mut registry = LogStreamRegistry::default();
    let (tx_a, rx_a) = tokio::sync::oneshot::channel::<()>();
    let (tx_b, mut rx_b) = tokio::sync::oneshot::channel::<()>();
    let h_a = tokio::spawn(std::future::pending::<()>()).abort_handle();
    let h_b = tokio::spawn(std::future::pending::<()>()).abort_handle();

    registry.register("ctx-a", 1, vec![tx_a], vec![h_a]);
    registry.register("ctx-b", 2, vec![tx_b], vec![h_b]);
    assert_eq!(registry.active_count_for_cluster("ctx-a"), 1);
    assert_eq!(registry.active_count_for_cluster("ctx-b"), 1);

    registry.stop_for_cluster("ctx-a");
    assert!(rx_a.await.is_ok(), "ctx-a stream must be stopped");
    assert!(rx_b.try_recv().is_err(), "ctx-b stream must stay live");
    assert_eq!(registry.active_count_for_cluster("ctx-a"), 0);
    assert_eq!(registry.active_count_for_cluster("ctx-b"), 1);

    registry.stop_all();
}

#[tokio::test]
async fn test_bridge_task_tracker_cancel_cluster_isolates_tasks_drains_and_streams() {
    let mut tracker = BridgeTaskTracker::default();
    let (watch_a, rx_watch_a) = tokio::sync::watch::channel(false);
    let (watch_b, rx_watch_b) = tokio::sync::watch::channel(false);
    let (log_a, rx_log_a) = tokio::sync::oneshot::channel::<()>();
    let (log_b, mut rx_log_b) = tokio::sync::oneshot::channel::<()>();
    let drain_a = tracker.register_drain_for_cluster("ctx-a", 10);
    let drain_b = tracker.register_drain_for_cluster("ctx-b", 20);

    tracker.spawn_for_cluster("ctx-a", std::future::pending::<()>());
    tracker.spawn_for_cluster("ctx-b", std::future::pending::<()>());
    tracker
        .log_streams
        .register("ctx-a", 1, vec![log_a], Vec::new());
    tracker
        .log_streams
        .register("ctx-b", 2, vec![log_b], Vec::new());
    tracker.resource_watchers.sync(
        "ctx-a",
        1,
        &[WatchResourceKind::Pods],
        |_| ActiveResourceWatcher::new(watch_a.clone(), Vec::new()),
    );
    tracker.resource_watchers.sync(
        "ctx-b",
        1,
        &[WatchResourceKind::Pods],
        |_| ActiveResourceWatcher::new(watch_b.clone(), Vec::new()),
    );

    tracker.cancel_cluster("ctx-a");

    assert_eq!(tracker.tracked_task_count_for_cluster("ctx-a"), 0);
    assert_eq!(tracker.tracked_task_count_for_cluster("ctx-b"), 1);
    assert!(*drain_a.borrow());
    assert!(!*drain_b.borrow());
    assert!(*rx_watch_a.borrow());
    assert!(!*rx_watch_b.borrow());
    assert!(rx_log_a.await.is_ok());
    assert!(rx_log_b.try_recv().is_err());

    tracker.cancel_all();
}

#[tokio::test]
async fn test_switch_cluster_reuses_pooled_connection_without_canceling_previous_watchers() {
    let mut mgr = KubeManager::new_empty(OrbitConfig::default());
    let uri = "http://127.0.0.1:1".parse().expect("uri");
    let client_a = kube::Client::try_from(kube::Config::new(uri)).expect("client a");
    let uri_b = "http://127.0.0.1:1".parse().expect("uri");
    let client_b = kube::Client::try_from(kube::Config::new(uri_b)).expect("client b");
    mgr.register_pooled_connection(
        "ctx-a".to_string(),
        client_a,
        &orbit_core::kubernetes::manager::ClusterSwitchOutcome {
            context_name: "ctx-a".to_string(),
            healthy: true,
            k8s_version: Some("v1.30.0".to_string()),
            error_message: None,
        },
        true,
    );
    mgr.register_pooled_connection(
        "ctx-b".to_string(),
        client_b,
        &orbit_core::kubernetes::manager::ClusterSwitchOutcome {
            context_name: "ctx-b".to_string(),
            healthy: true,
            k8s_version: Some("v1.31.0".to_string()),
            error_message: None,
        },
        true,
    );
    let manager = Arc::new(RwLock::new(mgr));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let mut tracker = BridgeTaskTracker::default();
    let (watch_b, rx_watch_b) = tokio::sync::watch::channel(false);
    tracker.resource_watchers.sync(
        "ctx-b",
        1,
        &[WatchResourceKind::Pods],
        |_| ActiveResourceWatcher::new(watch_b.clone(), Vec::new()),
    );

    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::SwitchCluster {
            cluster_id: "ctx-a".to_string(),
            generation: 5,
        },
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;

    match event_rx.recv().await.expect("expected ClusterConnected") {
        ClusterBridgeEvent::ClusterConnected {
            generation,
            outcome,
            reused_connection,
            evicted_cluster_id,
            ..
        } => {
            assert_eq!(generation, 5);
            assert_eq!(outcome.context_name, "ctx-a");
            assert!(reused_connection);
            assert!(evicted_cluster_id.is_none());
        }
        other => panic!("expected ClusterConnected, got {other:?}"),
    }
    assert!(!*rx_watch_b.borrow(), "previous cluster watchers must remain live");
    assert_eq!(manager.read().await.active_context.as_deref(), Some("ctx-a"));
    tracker.cancel_all();
}

#[tokio::test]
async fn test_disconnect_background_cluster_leaves_active_cluster_untouched() {
    let mut mgr = KubeManager::new_empty(OrbitConfig::default());
    for name in ["ctx-a", "ctx-b"] {
        let uri = "http://127.0.0.1:1".parse().expect("uri");
        let client = kube::Client::try_from(kube::Config::new(uri)).expect("client");
        mgr.register_pooled_connection(
            name.to_string(),
            client,
            &orbit_core::kubernetes::manager::ClusterSwitchOutcome {
                context_name: name.to_string(),
                healthy: true,
                k8s_version: Some("v1.31.0".to_string()),
                error_message: None,
            },
            true,
        );
    }
    let manager = Arc::new(RwLock::new(mgr));
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let mut tracker = BridgeTaskTracker::default();
    let (watch_a, rx_watch_a) = tokio::sync::watch::channel(false);
    let (watch_b, rx_watch_b) = tokio::sync::watch::channel(false);
    tracker.resource_watchers.sync(
        "ctx-a",
        1,
        &[WatchResourceKind::Pods],
        |_| ActiveResourceWatcher::new(watch_a.clone(), Vec::new()),
    );
    tracker.resource_watchers.sync(
        "ctx-b",
        1,
        &[WatchResourceKind::Pods],
        |_| ActiveResourceWatcher::new(watch_b.clone(), Vec::new()),
    );

    handle_bridge_command_with_tracker(
        ClusterBridgeCommand::DisconnectCluster {
            cluster_id: Some("ctx-a".to_string()),
            generation: 0,
        },
        &manager,
        &event_tx,
        &mut tracker,
    )
    .await;

    match event_rx.recv().await.expect("expected ClusterDisconnected") {
        ClusterBridgeEvent::ClusterDisconnected {
            previous_cluster_id,
            next_active_cluster_id,
            ..
        } => {
            assert_eq!(previous_cluster_id.as_deref(), Some("ctx-a"));
            assert_eq!(next_active_cluster_id.as_deref(), Some("ctx-b"));
        }
        other => panic!("expected ClusterDisconnected, got {other:?}"),
    }
    assert!(*rx_watch_a.borrow());
    assert!(!*rx_watch_b.borrow());
    assert_eq!(manager.read().await.active_context.as_deref(), Some("ctx-b"));
    tracker.cancel_all();
}
