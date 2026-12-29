use super::*;
use crate::components::resource_kind::resource_kind_meta_from_str;
use crate::state::WorkspaceResourcesState;
use crate::theme::{K8sResourceKind, OrbitTheme};
use orbit_core::kubernetes::models::{
    ConfigMapInfo, DeploymentInfo, HpaInfo, HpaTargetRef, NamespaceInfo, NodeInfo,
    PersistentVolumeInfo, PodInfo, PolicyInfo, Replicas, SecretInfo, ServiceInfo,
};

fn sample_cluster(id: &str, name: &str) -> ClusterInfo {
    ClusterInfo {
        id: id.to_string(),
        name: name.to_string(),
        status: "disconnected".to_string(),
        alias: None,
        tags: Vec::new(),
        server_url: Some("https://127.0.0.1:6443".to_string()),
        color: None,
        description: None,
        safe_mode: false,
    }
}

fn sample_namespace(name: &str) -> NamespaceInfo {
    NamespaceInfo {
        name: name.to_string(),
        status: "Active".to_string(),
        age: "1d".to_string(),
        labels: Default::default(),
        annotations: Default::default(),
        created: "2026-01-01T00:00:00Z".to_string(),
        uid: format!("uid-{name}"),
        is_system: false,
    }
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

fn sample_deployment(name: &str, namespace: &str) -> DeploymentInfo {
    DeploymentInfo {
        kind: "Deployment".to_string(),
        name: name.to_string(),
        namespace: namespace.to_string(),
        status: "Running".to_string(),
        conditions: None,
        replicas: Replicas {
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

fn sample_service(name: &str, namespace: &str) -> ServiceInfo {
    ServiceInfo {
        name: name.to_string(),
        namespace: namespace.to_string(),
        r#type: "ClusterIP".to_string(),
        cluster_ip: "10.96.0.10".to_string(),
        external_ip: "-".to_string(),
        ports: "80/TCP".to_string(),
        endpoints: "2 ready".to_string(),
        age: "1h".to_string(),
        session_affinity: "None".to_string(),
        internal_traffic_policy: None,
        created: String::new(),
        uid: format!("uid-svc-{name}"),
        selector: Default::default(),
        labels: Default::default(),
        ports_list: Vec::new(),
        endpoints_list: Vec::new(),
        events: Vec::new(),
    }
}

fn sample_configmap(name: &str, namespace: &str) -> ConfigMapInfo {
    ConfigMapInfo {
        name: name.to_string(),
        namespace: namespace.to_string(),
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
    }
}

fn sample_secret(name: &str, namespace: &str) -> SecretInfo {
    SecretInfo {
        name: name.to_string(),
        namespace: namespace.to_string(),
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
    }
}

fn sample_node(name: &str) -> NodeInfo {
    NodeInfo {
        name: name.to_string(),
        status: "Ready".to_string(),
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
        is_cordoned: false,
        node_info: None,
        addresses: Vec::new(),
        conditions: Vec::new(),
        taints: Vec::new(),
        capacity: None,
        allocatable: None,
        images_count: 0,
    }
}

fn sample_pv(name: &str) -> PersistentVolumeInfo {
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

fn sample_hpa(name: &str, namespace: &str) -> HpaInfo {
    HpaInfo {
        kind: "HorizontalPodAutoscaler".to_string(),
        name: name.to_string(),
        namespace: namespace.to_string(),
        status: "Active".to_string(),
        scale_target_ref: HpaTargetRef {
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

fn sample_webhook(name: &str, is_mutating: bool) -> PolicyInfo {
    let kind = if is_mutating {
        "MutatingWebhookConfiguration"
    } else {
        "ValidatingWebhookConfiguration"
    };
    PolicyInfo {
        uid: format!("uid-wh-{name}"),
        name: name.to_string(),
        r#type: "Admission Webhook".to_string(),
        scope: "Cluster".to_string(),
        namespace: String::new(),
        status: "Active".to_string(),
        mode: "Fail".to_string(),
        violations: 0,
        last_updated: "2d".to_string(),
        description: String::new(),
        rules: String::new(),
        kind: kind.to_string(),
    }
}

fn populated_resources() -> WorkspaceResourcesState {
    let mut resources = WorkspaceResourcesState::default();
    resources.pods.pods.push(sample_pod("api-pod-0", "prod"));
    resources
        .deployments
        .deployments
        .push(sample_deployment("web-frontend", "prod"));
    resources
        .services
        .services
        .push(sample_service("checkout-svc", "payments"));
    resources
        .configmaps
        .configmaps
        .push(sample_configmap("app-config", "prod"));
    resources
        .secrets
        .secrets
        .push(sample_secret("tls-cert", "prod"));
    resources.nodes.nodes.push(sample_node("worker-node-01"));
    resources
        .persistent_volumes
        .persistent_volumes
        .push(sample_pv("pv-data-01"));
    resources
        .list_views
        .hpas
        .hpas
        .push(sample_hpa("web-hpa", "prod"));
    resources
        .list_views
        .admission_webhooks
        .policies
        .push(sample_webhook("cert-manager-webhook", true));
    resources
}

#[test]
fn test_fuzzy_match_score_ranks_prefix_and_word_boundary_above_loose_subsequence() {
    assert_eq!(fuzzy_match_score("", "Deployments"), Some(0));
    assert!(
        fuzzy_match_score("pod", "Pods").unwrap()
            > fuzzy_match_score("pod", "Pod Security").unwrap()
    );
    assert!(fuzzy_match_score("dp", "Deployments").is_some());
    assert!(fuzzy_match_score("xyz", "Deployments").is_none());
}

#[test]
fn test_command_palette_catalog_includes_views_clusters_namespaces_and_actions() {
    let clusters = vec![
        sample_cluster("prod-ctx", "Production"),
        sample_cluster("dev-ctx", "Development"),
    ];
    let mut resources = WorkspaceResourcesState::default();
    resources.namespaces.cluster_id = Some("prod-ctx".to_string());
    resources.namespaces.namespaces = vec![
        sample_namespace("default"),
        sample_namespace("kube-system"),
        sample_namespace("payments"),
    ];
    resources
        .namespaces
        .toggle_namespace_for_view(WorkspaceView::Pods, "payments");

    let catalog = build_command_palette_items(
        &clusters,
        Some("prod-ctx"),
        &resources,
        Some(WorkspaceView::Pods),
    );
    assert!(
        catalog
            .iter()
            .any(|i| i.action == CommandPaletteAction::NavigateView(WorkspaceView::Pods))
    );
    assert!(
        catalog
            .iter()
            .any(|i| i.action == CommandPaletteAction::SwitchCluster("prod-ctx".to_string())
                && i.is_active)
    );
    assert!(
        catalog
            .iter()
            .any(|i| i.action == CommandPaletteAction::SwitchCluster("dev-ctx".to_string()))
    );
    assert!(
        catalog
            .iter()
            .any(|i| i.action == CommandPaletteAction::SelectAllNamespaces)
    );
    assert!(
        catalog
            .iter()
            .any(|i| i.action == CommandPaletteAction::ToggleNamespace("payments".to_string()))
    );
    assert!(
        catalog
            .iter()
            .any(|i| i.action == CommandPaletteAction::RefreshWorkspace)
    );
    assert!(
        catalog
            .iter()
            .any(|i| i.action == CommandPaletteAction::ToggleSidebar)
    );
    assert!(
        catalog
            .iter()
            .any(|i| i.action == CommandPaletteAction::ToggleTerminal)
    );
    assert!(
        catalog
            .iter()
            .any(|i| i.action == CommandPaletteAction::NewLocalTerminal)
    );
    assert!(
        catalog
            .iter()
            .any(|i| i.action == CommandPaletteAction::OpenSettings)
    );
    assert!(
        catalog
            .iter()
            .any(|i| i.action == CommandPaletteAction::ToggleNamespace("payments".to_string())
                && i.is_active)
    );
    assert!(
        catalog
            .iter()
            .any(|i| i.action == CommandPaletteAction::ClearNamespaceFilter)
    );

    // Switching to Deployments reflects Deployments' independent selection (All Namespaces)
    let deployments_catalog = build_command_palette_items(
        &clusters,
        Some("prod-ctx"),
        &resources,
        Some(WorkspaceView::Deployments),
    );
    assert!(
        deployments_catalog
            .iter()
            .any(|i| i.action == CommandPaletteAction::SelectAllNamespaces && i.is_active)
    );
    assert!(
        !deployments_catalog
            .iter()
            .any(|i| i.action == CommandPaletteAction::ClearNamespaceFilter)
    );

    // Non-namespaced views omit Namespace category items altogether
    for view in [
        Some(WorkspaceView::Nodes),
        Some(WorkspaceView::Namespaces),
        Some(WorkspaceView::Overview),
        None,
    ] {
        let scoped_catalog =
            build_command_palette_items(&clusters, Some("prod-ctx"), &resources, view);
        assert!(
            !scoped_catalog
                .iter()
                .any(|i| i.category == CommandPaletteCategory::Namespace),
            "Namespace items must be omitted for {:?}",
            view
        );
    }
}

#[test]
fn test_command_palette_keyboard_navigation_and_filtering_transitions() {
    let resources = WorkspaceResourcesState::default();
    let catalog = build_command_palette_items(&[], None, &resources, None);
    let mut state = CommandPaletteState::default();
    state.open();
    assert!(state.is_open);

    state.set_query("dep".to_string());
    let filtered = state.filter_items(&catalog);
    assert!(!filtered.is_empty());
    assert_eq!(
        filtered[0].action,
        CommandPaletteAction::NavigateView(WorkspaceView::Deployments)
    );
    assert_eq!(state.selected_index, 0);

    let all_len = 3;
    assert_eq!(
        state.handle_key_input("down", None, all_len),
        CommandPaletteKeyResult::Handled
    );
    assert_eq!(state.selected_index, 1);
    assert_eq!(
        state.handle_key_input("up", None, all_len),
        CommandPaletteKeyResult::Handled
    );
    assert_eq!(state.selected_index, 0);
    assert_eq!(
        state.handle_key_input("up", None, all_len),
        CommandPaletteKeyResult::Handled
    );
    assert_eq!(state.selected_index, 2);

    assert_eq!(
        state.handle_key_input("enter", None, all_len),
        CommandPaletteKeyResult::Execute(2)
    );

    assert_eq!(
        state.handle_key_input("escape", None, all_len),
        CommandPaletteKeyResult::Close
    );
    assert!(!state.is_open);
    assert!(state.query.is_empty());
}

#[test]
fn test_command_palette_handle_key_input_ignores_text_keys() {
    let mut state = CommandPaletteState::default();
    state.open();
    state.set_query("pod".to_string());

    assert_eq!(
        state.handle_key_input("backspace", None, 3),
        CommandPaletteKeyResult::Ignored
    );
    assert_eq!(
        state.handle_key_input("a", Some("a"), 3),
        CommandPaletteKeyResult::Ignored
    );
    assert_eq!(state.query, "pod");

    assert_eq!(
        state.handle_key_input("down", None, 3),
        CommandPaletteKeyResult::Handled
    );
    assert_eq!(
        state.handle_key_input("up", None, 3),
        CommandPaletteKeyResult::Handled
    );
    assert_eq!(
        state.handle_key_input("tab", None, 3),
        CommandPaletteKeyResult::Handled
    );
    assert_eq!(
        state.handle_key_input("enter", None, 3),
        CommandPaletteKeyResult::Execute(0)
    );
    assert_eq!(
        state.handle_key_input("escape", None, 3),
        CommandPaletteKeyResult::Close
    );
}

#[test]
fn test_picker_and_command_palette_exclude_standalone_logs() {
    use crate::navigation::{LogsTabTarget, WorkspaceTab};
    use crate::state::WorkspaceTabsState;

    let mut tabs = WorkspaceTabsState::new();
    tabs.activate_cluster("prod-ctx");
    tabs.open_picker();
    tabs.picker_query = "logs".to_string();
    assert!(
        tabs.filtered_picker_views().is_empty(),
        "Tab picker must not return standalone Logs view entries"
    );

    let resources = WorkspaceResourcesState::default();
    let catalog = build_command_palette_items(&[], None, &resources, None);
    let mut palette = CommandPaletteState::default();
    palette.open();
    palette.query = "logs".to_string();
    let filtered_views: Vec<_> = palette
        .filter_items(&catalog)
        .into_iter()
        .filter(|item| item.category == CommandPaletteCategory::View)
        .collect();
    assert!(
        filtered_views
            .iter()
            .all(|item| !item.label.eq_ignore_ascii_case("Logs")),
        "Command palette must not return standalone Logs view entries"
    );

    let target = LogsTabTarget {
        kind: "Pod".to_string(),
        namespace: "default".to_string(),
        name: "api-0".to_string(),
    };
    tabs.open_logs_tab(target.clone());
    let count_after_first = tabs.open_tabs().len();
    tabs.open_logs_tab(target.clone());
    assert_eq!(tabs.open_tabs().len(), count_after_first);
    assert_eq!(tabs.active_tab(), Some(WorkspaceTab::Logs(target)));
}

#[test]
fn test_search_everywhere_indexes_loaded_k8s_resources_with_kind_and_namespace_badge() {
    let resources = populated_resources();
    let catalog = build_command_palette_items(
        &[sample_cluster("prod-ctx", "Production")],
        Some("prod-ctx"),
        &resources,
        Some(WorkspaceView::Pods),
    );

    let pod = catalog
        .iter()
        .find(|i| {
            i.action
                == CommandPaletteAction::OpenResource {
                    view: WorkspaceView::Pods,
                    target: ResourceDrawerTarget::Pod {
                        name: "api-pod-0".to_string(),
                        namespace: "prod".to_string(),
                    },
                }
        })
        .expect("Pod item must be indexed");
    assert_eq!(pod.category, CommandPaletteCategory::Resource);
    assert_eq!(pod.badge.as_deref(), Some("prod"));
    assert_eq!(pod.resource_kind, Some(K8sResourceKind::Pod));

    let deploy = catalog
        .iter()
        .find(|i| {
            i.action
                == CommandPaletteAction::OpenResource {
                    view: WorkspaceView::Deployments,
                    target: ResourceDrawerTarget::Deployment {
                        name: "web-frontend".to_string(),
                        namespace: "prod".to_string(),
                    },
                }
        })
        .expect("Deployment item must be indexed");
    assert_eq!(deploy.badge.as_deref(), Some("prod"));
    assert_eq!(deploy.resource_kind, Some(K8sResourceKind::Deployment));

    let svc = catalog
        .iter()
        .find(|i| {
            i.action
                == CommandPaletteAction::OpenResource {
                    view: WorkspaceView::Services,
                    target: ResourceDrawerTarget::Service {
                        name: "checkout-svc".to_string(),
                        namespace: "payments".to_string(),
                    },
                }
        })
        .expect("Service item must be indexed");
    assert_eq!(svc.badge.as_deref(), Some("payments"));
    assert_eq!(svc.resource_kind, Some(K8sResourceKind::Service));

    assert!(catalog.iter().any(|i| {
        i.action
            == CommandPaletteAction::OpenResource {
                view: WorkspaceView::ConfigMaps,
                target: ResourceDrawerTarget::ConfigMap {
                    name: "app-config".to_string(),
                    namespace: "prod".to_string(),
                },
            }
            && i.resource_kind == Some(K8sResourceKind::ConfigMap)
    }));
    assert!(catalog.iter().any(|i| {
        i.action
            == CommandPaletteAction::OpenResource {
                view: WorkspaceView::Secrets,
                target: ResourceDrawerTarget::Secret {
                    name: "tls-cert".to_string(),
                    namespace: "prod".to_string(),
                },
            }
            && i.resource_kind == Some(K8sResourceKind::Secret)
    }));

    let node = catalog
        .iter()
        .find(|i| {
            i.action
                == CommandPaletteAction::OpenResource {
                    view: WorkspaceView::Nodes,
                    target: ResourceDrawerTarget::Node {
                        name: "worker-node-01".to_string(),
                    },
                }
        })
        .expect("Node item must be indexed");
    assert_eq!(node.badge, None);
    assert_eq!(node.resource_kind, Some(K8sResourceKind::Node));

    let pv = catalog
        .iter()
        .find(|i| {
            i.action
                == CommandPaletteAction::OpenResource {
                    view: WorkspaceView::PersistentVolumes,
                    target: ResourceDrawerTarget::PersistentVolume {
                        name: "pv-data-01".to_string(),
                    },
                }
        })
        .expect("PV item must be indexed");
    assert_eq!(pv.badge, None);
    assert_eq!(pv.resource_kind, None);

    assert!(catalog.iter().any(|i| {
        i.action
            == CommandPaletteAction::OpenResource {
                view: WorkspaceView::Hpas,
                target: ResourceDrawerTarget::Hpa {
                    name: "web-hpa".to_string(),
                    namespace: "prod".to_string(),
                },
            }
            && i.resource_kind == Some(K8sResourceKind::Hpa)
    }));
    assert!(catalog.iter().any(|i| {
        i.action
            == CommandPaletteAction::OpenResource {
                view: WorkspaceView::AdmissionWebhooks,
                target: ResourceDrawerTarget::AdmissionWebhook {
                    is_mutating: true,
                    name: "cert-manager-webhook".to_string(),
                },
            }
            && i.badge.is_none()
    }));
}

#[test]
fn test_search_everywhere_skips_resources_when_disconnected() {
    let resources = populated_resources();
    let catalog = build_command_palette_items(&[], None, &resources, None);
    assert!(
        !catalog
            .iter()
            .any(|i| i.category == CommandPaletteCategory::Resource),
        "Disconnected palette must not index cluster resources"
    );
}

#[test]
fn test_search_everywhere_category_filter_and_tab_cycling() {
    let resources = populated_resources();
    let catalog = build_command_palette_items(
        &[sample_cluster("prod-ctx", "Production")],
        Some("prod-ctx"),
        &resources,
        Some(WorkspaceView::Pods),
    );
    let mut state = CommandPaletteState::default();
    state.open();
    assert_eq!(state.category_filter, None);

    state.set_category_filter(Some(CommandPaletteCategory::Resource));
    assert_eq!(state.selected_index, 0);
    let only_resources = state.filter_items(&catalog);
    assert!(!only_resources.is_empty());
    assert!(
        only_resources
            .iter()
            .all(|i| i.category == CommandPaletteCategory::Resource)
    );

    // Cycle from None -> Resource -> View -> Cluster -> Namespace -> Action -> None via Tab
    state.set_category_filter(None);
    state.selected_index = 2;
    let expected = [
        Some(CommandPaletteCategory::Resource),
        Some(CommandPaletteCategory::View),
        Some(CommandPaletteCategory::Cluster),
        Some(CommandPaletteCategory::Namespace),
        Some(CommandPaletteCategory::Action),
        None,
    ];
    for next in expected {
        assert_eq!(
            state.handle_key_input("tab", None, 10),
            CommandPaletteKeyResult::Handled
        );
        assert_eq!(state.category_filter, next);
        assert_eq!(state.selected_index, 0);
    }

    state.set_category_filter(Some(CommandPaletteCategory::Action));
    state.close();
    assert_eq!(state.category_filter, None);
}

#[test]
fn test_search_everywhere_category_filter_prev_cycling() {
    let mut state = CommandPaletteState::default();
    state.open();
    assert_eq!(state.category_filter, None);

    let expected = [
        Some(CommandPaletteCategory::Action),
        Some(CommandPaletteCategory::Namespace),
        Some(CommandPaletteCategory::Cluster),
        Some(CommandPaletteCategory::View),
        Some(CommandPaletteCategory::Resource),
        None,
    ];
    for prev in expected {
        state.selected_index = 2;
        state.cycle_category_filter_prev();
        assert_eq!(state.category_filter, prev);
        assert_eq!(state.selected_index, 0);
    }
}

#[test]
fn test_search_everywhere_ranks_resource_name_and_namespace_queries_and_caps_results() {
    let mut resources = populated_resources();
    for i in 0..250 {
        resources
            .pods
            .pods
            .push(sample_pod(&format!("bulk-worker-pod-{i:03}"), "staging"));
    }

    let catalog = build_command_palette_items(
        &[sample_cluster("prod-ctx", "Production")],
        Some("prod-ctx"),
        &resources,
        Some(WorkspaceView::Pods),
    );
    let mut state = CommandPaletteState::default();
    state.open();

    // Empty query with All filter caps resource preview so other categories stay reachable
    let empty_all = state.filter_items(&catalog);
    let resource_count = empty_all
        .iter()
        .filter(|i| i.category == CommandPaletteCategory::Resource)
        .count();
    assert_eq!(resource_count, EMPTY_QUERY_RESOURCE_CAP);
    assert!(
        empty_all
            .iter()
            .any(|i| i.category == CommandPaletteCategory::View)
    );
    assert!(empty_all.len() <= MAX_PALETTE_RESULTS);

    // Empty query with explicit Resource filter caps at MAX_PALETTE_RESULTS
    state.set_category_filter(Some(CommandPaletteCategory::Resource));
    let empty_resources = state.filter_items(&catalog);
    assert_eq!(empty_resources.len(), MAX_PALETTE_RESULTS);

    // Specific resource name query
    state.set_category_filter(None);
    state.query = "api-pod".to_string();
    let by_name = state.filter_items(&catalog);
    assert_eq!(by_name[0].label.as_ref(), "api-pod-0");

    // Multi-token namespace + kind alias query
    state.query = "payments svc".to_string();
    let by_ns_and_kind = state.filter_items(&catalog);
    assert_eq!(by_ns_and_kind[0].label.as_ref(), "checkout-svc");
    assert_eq!(by_ns_and_kind[0].badge.as_deref(), Some("payments"));

    // Multi-token kind alias + name query
    state.query = "deploy web".to_string();
    let by_kind_and_name = state.filter_items(&catalog);
    assert_eq!(by_kind_and_name[0].label.as_ref(), "web-frontend");

    // Broad query matching 250 pods caps at MAX_PALETTE_RESULTS
    state.query = "bulk-worker".to_string();
    let broad = state.filter_items(&catalog);
    assert_eq!(broad.len(), MAX_PALETTE_RESULTS);
}

#[test]
fn test_command_palette_category_order_and_resource_kind_icon_alignment() {
    assert_eq!(
        CommandPaletteCategory::ALL,
        [
            CommandPaletteCategory::Resource,
            CommandPaletteCategory::View,
            CommandPaletteCategory::Cluster,
            CommandPaletteCategory::Namespace,
            CommandPaletteCategory::Action,
        ]
    );
    assert_eq!(CommandPaletteCategory::Resource.label(), "Resources");

    let theme = OrbitTheme::from_config(
        &orbit_core::config::OrbitConfig::default(),
        gpui::WindowAppearance::Dark,
    );
    let resources = populated_resources();
    let catalog = build_command_palette_items(&[], Some("prod-ctx"), &resources, None);

    let pod = catalog
        .iter()
        .find(|i| i.label.as_ref() == "api-pod-0")
        .expect("pod item");
    let pod_meta = resource_kind_meta_from_str("Pod", &theme);
    assert_eq!(char::from(pod.icon), char::from(pod_meta.icon));
    assert_eq!(pod.resource_kind, pod_meta.k8s_kind);

    let pv = catalog
        .iter()
        .find(|i| i.label.as_ref() == "pv-data-01")
        .expect("pv item");
    let pv_meta = resource_kind_meta_from_str("PersistentVolume", &theme);
    assert_eq!(char::from(pv.icon), char::from(pv_meta.icon));
    assert_eq!(pv.resource_kind, pv_meta.k8s_kind);
}

#[test]
fn test_search_everywhere_generates_unique_ids_for_webhooks_and_hyphenated_resources() {
    let mut resources = WorkspaceResourcesState::default();
    resources
        .list_views
        .admission_webhooks
        .policies
        .push(sample_webhook("cert-manager-webhook", true));
    resources
        .list_views
        .admission_webhooks
        .policies
        .push(sample_webhook("cert-manager-webhook", false));
    resources.pods.pods.push(sample_pod("c", "a-b"));
    resources.pods.pods.push(sample_pod("b-c", "a"));

    let catalog = build_command_palette_items(&[], Some("prod-ctx"), &resources, None);
    let ids: Vec<&str> = catalog
        .iter()
        .filter(|i| i.category == CommandPaletteCategory::Resource)
        .map(|i| i.id.as_ref())
        .collect();
    assert_eq!(ids.len(), 4);
    let unique: std::collections::HashSet<&str> = ids.iter().copied().collect();
    assert_eq!(unique.len(), 4, "Resource item IDs must be unique: {ids:?}");
}

#[test]
fn test_search_everywhere_groups_non_empty_query_results_without_interleaving_categories() {
    let resources = populated_resources();
    let catalog = build_command_palette_items(
        &[sample_cluster("prod-ctx", "Production")],
        Some("prod-ctx"),
        &resources,
        Some(WorkspaceView::Pods),
    );
    let mut state = CommandPaletteState::default();
    state.open();
    state.query = "pod".to_string();

    let filtered = state.filter_items(&catalog);
    assert!(filtered.len() >= 2);
    let mut seen_categories = Vec::new();
    for item in &filtered {
        if seen_categories.last() != Some(&item.category) {
            assert!(
                !seen_categories.contains(&item.category),
                "Category {:?} appeared non-contiguously in {:?}",
                item.category,
                filtered
                    .iter()
                    .map(|i| (i.category, i.label.as_ref()))
                    .collect::<Vec<_>>()
            );
            seen_categories.push(item.category);
        }
    }
    assert!(seen_categories.len() >= 2);
}

#[test]
fn test_begin_search_everywhere_loads_dispatches_unloaded_collections_and_is_idempotent() {
    let mut resources = WorkspaceResourcesState::default();
    assert!(!resources.is_loading_search_resources());

    let first_cmds = resources.begin_search_everywhere_loads("prod-ctx");
    assert_eq!(
        first_cmds.len(),
        24,
        "Expected non-blocking load commands for all 24 indexed resource collections"
    );
    assert!(resources.is_loading_search_resources());

    // Calling again for the same cluster while loading/loaded must not re-dispatch
    let second_cmds = resources.begin_search_everywhere_loads("prod-ctx");
    assert!(second_cmds.is_empty());
}

#[test]
fn test_command_palette_up_and_down_clamp_out_of_bounds_selection() {
    let mut state = CommandPaletteState {
        is_open: true,
        selected_index: 5,
        ..Default::default()
    };
    assert_eq!(
        state.handle_key_input("up", None, 2),
        CommandPaletteKeyResult::Handled
    );
    assert_eq!(state.selected_index, 0);

    state.selected_index = 5;
    assert_eq!(
        state.handle_key_input("down", None, 2),
        CommandPaletteKeyResult::Handled
    );
    assert_eq!(state.selected_index, 0);
}
