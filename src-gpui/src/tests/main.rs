use std::collections::HashMap;

use gpui::{
    Bounds, MouseButton, MouseMoveEvent, SharedString, Window, WindowAppearance, WindowBounds,
    WindowDecorations, div, px, size,
};
use lucide_icons::Icon;
use orbit_core::config::OrbitConfig;
use orbit_core::kubernetes::models::ClusterInfo;
use tokio::sync::mpsc;

use super::*;
use crate::app::{
    namespace_dropdown_menu_id, namespace_option_all_id, namespace_option_row_id,
    namespace_selector_btn_id,
};
use crate::components::{ActionToastKind, ResourceDrawerTabId, ResourceDrawerTarget};
use crate::components::{
    ActionToastState, ActiveShellDrawer, CommandPaletteAction, ConfirmDialogState,
    ContextMenuEntry, NotificationSeverity, PortForwardModalState, ResourceDrawerState,
    WorkloadActionDialogState, WorkloadActionModalState,
};
use crate::icons::theme_mode_tooltip;
use crate::navigation::{
    ACTIVITY_BAR_WIDTH, EditTabTarget, LogsTabTarget, SidebarCategory, SidebarLayoutState,
    WorkspaceTab, WorkspaceView,
};
use crate::shell::coordinator::*;
use crate::shell::dialog::ActiveShellDialog;
use crate::state::{
    AddClusterModalState, ClusterBridgeCommand, ClusterBridgeEvent, ClusterConnectionState,
    ClusterSwitcherState, NamespaceFilterState, NamespaceLoadStatus, WorkloadActionKind,
    WorkspaceResourcesState, WorkspaceTabsState,
};
use crate::state::{DeploymentsState, PortForwardsState};
use crate::theme::{AccentColor, SemanticColorsPreference, UiStyle};
use crate::theme::{OrbitTheme, ThemeMode};
use gpui::WindowBackgroundAppearance;

#[test]
fn test_apply_bridge_event_cluster_added_updates_clusters_and_handles_unreachable_outcome() {
    let mut state = ClusterSwitcherState::default();
    let mut sidebar = SidebarLayoutState::default();
    let mut resources = WorkspaceResourcesState::default();

    let cluster = ClusterInfo {
        id: "added-ctx".to_string(),
        name: "added-ctx".to_string(),
        status: "disconnected".to_string(),
        alias: None,
        tags: Vec::new(),
        color: None,
        description: None,
        server_url: Some("https://127.0.0.1:6443".to_string()),
        safe_mode: false,
    };

    let mut modal = AddClusterModalState::default();
    modal.open(&[]);
    modal.is_submitting = true;

    // 1. Healthy switch outcome
    let healthy_event = ClusterBridgeEvent::ClusterAdded {
        added_contexts: vec!["added-ctx".to_string()],
        clusters: vec![cluster.clone()],
        switch_outcome: Some(orbit_core::kubernetes::manager::ClusterSwitchOutcome {
            context_name: "added-ctx".to_string(),
            healthy: true,
            k8s_version: Some("v1.31.0".to_string()),
            error_message: None,
        }),
        profile: None,
    };
    apply_add_cluster_modal_event(&mut modal, &healthy_event);
    assert!(!modal.is_open);

    let cmds =
        apply_cluster_event_with_workspace(&mut state, &mut sidebar, &mut resources, healthy_event);
    assert_eq!(state.clusters.len(), 1);
    assert!(matches!(
        state.connection_state,
        ClusterConnectionState::Connected { .. }
    ));
    assert!(!cmds.is_empty());

    // 2. Unreachable switch outcome
    let unreachable_event = ClusterBridgeEvent::ClusterAdded {
        added_contexts: vec!["added-ctx".to_string()],
        clusters: vec![cluster],
        switch_outcome: Some(orbit_core::kubernetes::manager::ClusterSwitchOutcome {
            context_name: "added-ctx".to_string(),
            healthy: false,
            k8s_version: None,
            error_message: Some("connection refused".to_string()),
        }),
        profile: None,
    };
    apply_cluster_event_with_workspace(&mut state, &mut sidebar, &mut resources, unreachable_event);
    assert!(matches!(
        state.connection_state,
        ClusterConnectionState::Unreachable { .. }
    ));
}

#[test]
fn test_apply_bridge_event_add_cluster_failed_preserves_modal_open_with_error() {
    let mut modal = AddClusterModalState::default();
    modal.open(&[]);
    modal.is_submitting = true;

    let failed_event = ClusterBridgeEvent::AddClusterFailed {
        message: "Context 'dup' already exists in Orbit".to_string(),
    };
    apply_add_cluster_modal_event(&mut modal, &failed_event);

    assert!(modal.is_open);
    assert!(!modal.is_submitting);
    assert_eq!(
        modal.submit_error.as_deref(),
        Some("Context 'dup' already exists in Orbit")
    );
}

#[test]
fn test_gpui_exit_code_for_window_open_returns_failure_on_error() {
    assert_eq!(
        format!("{:?}", gpui_exit_code_for_window_open(false)),
        format!("{:?}", std::process::ExitCode::SUCCESS),
        "Normal window open must yield ExitCode::SUCCESS"
    );
    assert_eq!(
        format!("{:?}", gpui_exit_code_for_window_open(true)),
        format!("{:?}", std::process::ExitCode::FAILURE),
        "Window open failure must yield ExitCode::FAILURE"
    );
    assert_ne!(
        format!("{:?}", gpui_exit_code_for_window_open(false)),
        format!("{:?}", gpui_exit_code_for_window_open(true)),
        "Success and failure exit codes must differ"
    );
}

#[test]
fn test_window_options_and_shell_defaults() {
    assert_eq!(OrbitShell::WINDOW_TITLE, "Orbit");
    const {
        assert!(OrbitShell::DEFAULT_WIDTH >= 800.0);
        assert!(OrbitShell::DEFAULT_HEIGHT >= 600.0);
    }

    let theme = OrbitTheme::resolve(
        ThemeMode::Dark,
        UiStyle::Flat,
        AccentColor::Blue,
        SemanticColorsPreference::default(),
        WindowAppearance::Dark,
    );
    let bounds = Bounds::new(
        gpui::point(px(0.0), px(0.0)),
        size(
            px(OrbitShell::DEFAULT_WIDTH),
            px(OrbitShell::DEFAULT_HEIGHT),
        ),
    );
    let opts = OrbitShell::window_options_for_theme(bounds, &theme);
    assert_eq!(opts.window_decorations, Some(WindowDecorations::Client));
    assert_eq!(
        opts.titlebar.as_ref().map(|t| t.appears_transparent),
        Some(true)
    );
    assert_eq!(
        opts.titlebar
            .as_ref()
            .and_then(|t| t.traffic_light_position),
        Some(gpui::point(
            px(12.0),
            px(crate::components::MACOS_TRAFFIC_LIGHT_Y),
        ))
    );
    assert!(opts.is_resizable);
    assert!(opts.is_movable);
    match opts.window_bounds {
        Some(WindowBounds::Windowed(b)) => {
            assert!(f32::from(b.size.width) >= 800.0);
            assert!(f32::from(b.size.height) >= 600.0);
        }
        _ => panic!("Expected WindowBounds::Windowed"),
    }
    let title = opts
        .titlebar
        .as_ref()
        .and_then(|t| t.title.as_ref())
        .map(|s| s.as_ref());
    assert_eq!(title, Some("Orbit"));
}

#[test]
fn test_shell_overlay_top_offsets_account_for_titlebar() {
    assert_eq!(OrbitShell::TITLEBAR_HEIGHT, 38.0);
    assert_eq!(
        OrbitShell::header_dropdown_top_offset(),
        OrbitShell::TITLEBAR_HEIGHT + 4.0
    );
    assert_eq!(OrbitShell::header_dropdown_top_offset(), 42.0);
    assert_eq!(
        OrbitShell::tab_picker_top_offset(),
        OrbitShell::TITLEBAR_HEIGHT + crate::components::TAB_BAR_HEIGHT + 4.0
    );
    assert_eq!(OrbitShell::tab_picker_top_offset(), 74.0);
}

#[test]
fn test_cluster_and_namespace_dropdown_escape_dismissal() {
    let mut cluster_state = ClusterSwitcherState::new();
    cluster_state.dropdown_open = true;
    assert!(!dismiss_cluster_dropdown_on_escape("a", &mut cluster_state));
    assert!(cluster_state.dropdown_open);
    assert!(dismiss_cluster_dropdown_on_escape(
        "Escape",
        &mut cluster_state
    ));
    assert!(!cluster_state.dropdown_open);
    assert!(!dismiss_cluster_dropdown_on_escape(
        "escape",
        &mut cluster_state
    ));

    let mut ns_state = NamespaceFilterState::default();
    ns_state.open_dropdown_for(&WorkspaceTab::View(WorkspaceView::Pods).tab_id());
    ns_state.set_search_query_for(&WorkspaceTab::View(WorkspaceView::Pods).tab_id(), "kube".to_string());
    assert!(ns_state.handle_search_key(&WorkspaceTab::View(WorkspaceView::Pods).tab_id(), "escape", None));
    assert!(!ns_state.is_dropdown_open_for(&WorkspaceTab::View(WorkspaceView::Pods).tab_id()));
    assert!(ns_state.search_query_for(&WorkspaceTab::View(WorkspaceView::Pods).tab_id()).is_empty());
}

#[test]
fn test_namespace_trigger_visibility_and_indicators_preserved() {
    use crate::navigation::{EditTabTarget, LogsTabTarget, WorkspaceTab};
    use orbit_core::kubernetes::models::NamespaceInfo;

    let pods_tab = WorkspaceTab::View(WorkspaceView::Pods);
    assert!(!should_show_in_view_namespace_trigger(
        &ClusterConnectionState::Disconnected,
        Some(&pods_tab),
    ));
    assert!(!should_show_in_view_namespace_trigger(
        &ClusterConnectionState::Connecting {
            cluster_id: "prod".to_string(),
            display_name: "Prod".to_string(),
        },
        Some(&pods_tab),
    ));
    assert!(!should_show_in_view_namespace_trigger(
        &ClusterConnectionState::Unreachable {
            cluster_id: "prod".to_string(),
            display_name: "Prod".to_string(),
            server_url: None,
            error_message: "timeout".to_string(),
        },
        Some(&pods_tab),
    ));
    assert!(!should_show_in_view_namespace_trigger(
        &ClusterConnectionState::Error {
            cluster_id: Some("prod".to_string()),
            display_name: Some("Prod".to_string()),
            error_message: "auth failed".to_string(),
        },
        Some(&pods_tab),
    ));
    let connected = ClusterConnectionState::Connected {
        cluster_id: "prod".to_string(),
        display_name: "Prod".to_string(),
        k8s_version: Some("v1.31.1".to_string()),
    };
    for namespaced in [
        WorkspaceView::Pods,
        WorkspaceView::WorkloadsOverview,
        WorkspaceView::StorageOverview,
    ] {
        assert!(
            should_show_in_view_namespace_trigger(
                &connected,
                Some(&WorkspaceTab::View(namespaced))
            ),
            "{namespaced:?} must show the in-view namespace trigger"
        );
    }
    for non_namespaced in [
        WorkspaceView::Overview,
        WorkspaceView::Nodes,
        WorkspaceView::Namespaces,
        WorkspaceView::PortForward,
        WorkspaceView::PersistentVolumes,
        WorkspaceView::StorageClasses,
        WorkspaceView::AdmissionWebhooks,
    ] {
        assert!(
            !should_show_in_view_namespace_trigger(
                &connected,
                Some(&WorkspaceTab::View(non_namespaced)),
            ),
            "{non_namespaced:?} must not show the in-view namespace trigger"
        );
    }
    assert!(!should_show_in_view_namespace_trigger(
        &connected,
        Some(&WorkspaceTab::Logs(LogsTabTarget {
            kind: "Pod".to_string(),
            namespace: "default".to_string(),
            name: "api-0".to_string(),
        })),
    ));
    assert!(!should_show_in_view_namespace_trigger(
        &connected,
        Some(&WorkspaceTab::Edit(EditTabTarget::new_edit(
            "Deployment",
            Some("default".to_string()),
            "api",
        ))),
    ));
    assert!(!should_show_in_view_namespace_trigger(&connected, None));

    let theme = OrbitTheme::from_config(&OrbitConfig::default(), WindowAppearance::Dark);
    let mut ns_state = NamespaceFilterState::default();

    let idle = namespace_trigger_presentation(&ns_state, Some(WorkspaceView::Pods), &theme);
    assert!(!idle.is_loading);
    assert!(!idle.is_error);
    assert!(!idle.is_filtered);
    assert_eq!(idle.indicator_color, theme.text.secondary);

    ns_state.begin_load_for_cluster("prod");
    let loading = namespace_trigger_presentation(&ns_state, Some(WorkspaceView::Pods), &theme);
    assert!(loading.is_loading);
    assert!(!loading.is_error);
    assert_eq!(loading.indicator_color, theme.semantic.warning.solid);

    ns_state.apply_failed("prod", 1, "denied".to_string());
    let err = namespace_trigger_presentation(&ns_state, Some(WorkspaceView::Pods), &theme);
    assert!(!err.is_loading);
    assert!(err.is_error);
    assert_eq!(err.indicator_color, theme.semantic.danger.solid);

    ns_state.apply_loaded(
        "prod",
        1,
        vec![NamespaceInfo {
            name: "default".to_string(),
            status: "Active".to_string(),
            is_system: false,
            age: "1d".to_string(),
            labels: Default::default(),
            annotations: Default::default(),
            uid: "uid-default".to_string(),
            created: "2026-01-01T00:00:00Z".to_string(),
        }],
    );
    let loaded_all = namespace_trigger_presentation(&ns_state, Some(WorkspaceView::Pods), &theme);
    assert!(!loaded_all.is_loading);
    assert!(!loaded_all.is_error);
    assert!(!loaded_all.is_filtered);
    assert_eq!(loaded_all.indicator_color, theme.text.secondary);

    ns_state.toggle_namespace_for_view(WorkspaceView::Pods, "default");
    let loaded_filtered =
        namespace_trigger_presentation(&ns_state, Some(WorkspaceView::Pods), &theme);
    assert!(loaded_filtered.is_filtered);
    assert_eq!(loaded_filtered.indicator_color, theme.accent.accent);
}

#[test]
fn test_titlebar_left_controls_does_not_render_namespace_trigger() {
    let main_src = include_str!("../app/shell_impl/titlebar.rs");
    assert!(
        main_src.contains("fn render_titlebar_center_controls("),
        "titlebar.rs must define render_titlebar_center_controls"
    );
    assert!(
        !main_src.contains("fn render_titlebar_left_controls("),
        "titlebar.rs must not define render_titlebar_left_controls"
    );
    assert!(
        !main_src.contains("fn render_titlebar_right_controls("),
        "titlebar.rs must not define render_titlebar_right_controls"
    );
    assert!(
        !main_src.contains("cluster-switcher-btn"),
        "titlebar.rs must not render cluster-switcher-btn"
    );
    assert!(
        !main_src.contains("refresh-clusters-btn"),
        "titlebar.rs must not render refresh-clusters-btn"
    );
    assert!(
        !main_src.contains("switch-to-old-ui"),
        "titlebar.rs must not render switch-to-old-ui"
    );
}

#[test]
fn test_windows_pe_metadata_and_icon_resource_config() {
    let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let cargo_toml = std::fs::read_to_string(manifest_dir.join("Cargo.toml"))
        .expect("src-gpui/Cargo.toml must be readable");
    assert!(
        cargo_toml.contains("[[bin]]") && cargo_toml.contains("name = \"orbit\""),
        "Cargo.toml must declare [[bin]] name = \"orbit\""
    );
    assert!(
        cargo_toml.contains("tauri-winres"),
        "Cargo.toml must declare tauri-winres build-dependency"
    );

    let build_rs = std::fs::read_to_string(manifest_dir.join("build.rs"))
        .expect("src-gpui/build.rs must exist and be readable");
    assert!(
        build_rs.contains("../assets/icons/icon.ico")
            && build_rs.contains("set_icon_with_id(")
            && build_rs.contains("\"1\""),
        "build.rs must embed icon.ico with resource ID \"1\""
    );
    assert!(
        build_rs.contains("\"FileDescription\", \"Orbit\""),
        "build.rs must set FileDescription to Orbit"
    );
    assert!(
        build_rs.contains("\"ProductName\", \"Orbit\""),
        "build.rs must set ProductName to Orbit"
    );
    assert!(
        build_rs.contains("\"OriginalFilename\", \"orbit.exe\""),
        "build.rs must set OriginalFilename to orbit.exe"
    );
    assert!(
        build_rs.contains("\"InternalName\", \"Orbit\""),
        "build.rs must set InternalName to Orbit"
    );
    assert!(
        build_rs.contains("compile_for(&[\"orbit\"])"),
        "build.rs must call compile_for(&[\"orbit\"])"
    );
}

#[test]
fn test_status_formatting_uses_orbit_theme_and_window_background_tracks_style() {
    let theme_flat = OrbitTheme::resolve(
        ThemeMode::Dark,
        UiStyle::Flat,
        AccentColor::Blue,
        SemanticColorsPreference::default(),
        WindowAppearance::Dark,
    );
    let theme_glass = OrbitTheme::resolve(
        ThemeMode::Dark,
        UiStyle::Glass,
        AccentColor::Blue,
        SemanticColorsPreference::default(),
        WindowAppearance::Dark,
    );
    let theme_paper = OrbitTheme::resolve(
        ThemeMode::Light,
        UiStyle::Paper,
        AccentColor::Blue,
        SemanticColorsPreference::default(),
        WindowAppearance::Light,
    );

    let bounds = Bounds::new(
        gpui::point(px(0.0), px(0.0)),
        size(
            px(OrbitShell::DEFAULT_WIDTH),
            px(OrbitShell::DEFAULT_HEIGHT),
        ),
    );
    assert_eq!(
        OrbitShell::window_options_for_theme(bounds, &theme_flat).window_background,
        WindowBackgroundAppearance::Opaque
    );
    assert_eq!(
        OrbitShell::window_options_for_theme(bounds, &theme_glass).window_background,
        WindowBackgroundAppearance::Blurred
    );
    assert_eq!(
        OrbitShell::window_options_for_theme(bounds, &theme_paper).window_background,
        WindowBackgroundAppearance::Opaque
    );

    let mut state = ClusterSwitcherState::new();
    assert_eq!(
        format_cluster_status(&state),
        StatusPresentation {
            status_label: "Disconnected",
            tone: StatusTone::Muted,
            pill_label: "Select Cluster".to_string(),
        }
    );

    state.connection_state = ClusterConnectionState::Connecting {
        cluster_id: "prod-ctx".to_string(),
        display_name: "Prod US".to_string(),
    };
    assert_eq!(
        format_cluster_status(&state),
        StatusPresentation {
            status_label: "Connecting",
            tone: StatusTone::Warning,
            pill_label: "Prod US".to_string(),
        }
    );

    state.connection_state = ClusterConnectionState::Connected {
        cluster_id: "prod-ctx".to_string(),
        display_name: "Prod US".to_string(),
        k8s_version: Some("v1.31.2".to_string()),
    };
    assert_eq!(
        format_cluster_status(&state),
        StatusPresentation {
            status_label: "Connected",
            tone: StatusTone::Success,
            pill_label: "Prod US".to_string(),
        }
    );

    state.connection_state = ClusterConnectionState::Unreachable {
        cluster_id: "prod-ctx".to_string(),
        display_name: "Prod US".to_string(),
        server_url: Some("http://127.0.0.1:1".to_string()),
        error_message: "connection refused".to_string(),
    };
    assert_eq!(
        format_cluster_status(&state),
        StatusPresentation {
            status_label: "Unreachable",
            tone: StatusTone::Danger,
            pill_label: "Prod US".to_string(),
        }
    );

    state.connection_state = ClusterConnectionState::Error {
        cluster_id: None,
        display_name: None,
        error_message: "No kubeconfig loaded".to_string(),
    };
    assert_eq!(
        format_cluster_status(&state),
        StatusPresentation {
            status_label: "Error",
            tone: StatusTone::Danger,
            pill_label: "Select Cluster".to_string(),
        }
    );
}

#[test]
fn test_workspace_view_presentation_and_cluster_connect_sidebar_transition() {
    use crate::navigation::{SidebarCategory, SidebarLayoutState, WorkspaceView};
    use crate::state::ClusterBridgeEvent;
    use crate::theme::K8sResourceKind;
    use orbit_core::kubernetes::manager::ClusterSwitchOutcome;
    use orbit_core::kubernetes::models::UserProfileInfo;

    let theme = OrbitTheme::resolve(
        ThemeMode::Dark,
        UiStyle::Flat,
        AccentColor::Blue,
        SemanticColorsPreference::default(),
        WindowAppearance::Dark,
    );

    let mut sidebar = SidebarLayoutState::new();
    assert_eq!(sidebar.active_category, SidebarCategory::Clusters);

    sidebar.select_view(WorkspaceView::Overview);
    assert_eq!(
        sidebar.active_view.breadcrumb(),
        ("Overview & Core", "Overview")
    );
    assert_eq!(sidebar.active_view.resource_kind(), None);

    sidebar.toggle_category(SidebarCategory::Workloads);
    assert_eq!(sidebar.active_view, WorkspaceView::Deployments);
    assert_eq!(
        sidebar.active_view.breadcrumb(),
        ("Workloads", "Deployments")
    );
    assert_eq!(
        sidebar.active_view.resource_kind(),
        Some(K8sResourceKind::Deployment)
    );
    assert_eq!(
        sidebar
            .active_view
            .resource_kind()
            .map(|k| theme.k8s_color(k)),
        Some(theme.k8s.deployment)
    );

    sidebar.select_view(WorkspaceView::Services);
    assert_eq!(sidebar.active_view.breadcrumb(), ("Network", "Services"));
    assert_eq!(
        sidebar
            .active_view
            .resource_kind()
            .map(|k| theme.k8s_color(k)),
        Some(theme.k8s.service)
    );

    // ClusterConnected transitions state -> Connected and sidebar Clusters -> Core
    let mut switcher = ClusterSwitcherState::new();
    let mut connect_sidebar = SidebarLayoutState::new();
    let event = ClusterBridgeEvent::ClusterConnected {
        generation: 0,
        outcome: ClusterSwitchOutcome {
            context_name: "prod-ctx".to_string(),
            healthy: true,
            k8s_version: Some("v1.31.2".to_string()),
            error_message: None,
        },
        clusters: vec![],
        profile: UserProfileInfo {
            active_context: Some("prod-ctx".to_string()),
            cluster_name: Some("Prod US".to_string()),
            server_url: Some("https://k8s.example.com".to_string()),
            user_name: Some("admin".to_string()),
            auth_type: "client-certificate".to_string(),
            kubeconfig_paths: vec![],
            k8s_version: Some("v1.31.2".to_string()),
        },
        reused_connection: false,
        evicted_cluster_id: None,
    };
    let mut throwaway_resources = WorkspaceResourcesState::default();
    apply_cluster_event_with_workspace(
        &mut switcher,
        &mut connect_sidebar,
        &mut throwaway_resources,
        event,
    );

    assert!(matches!(
        switcher.connection_state,
        ClusterConnectionState::Connected { .. }
    ));
    assert_eq!(connect_sidebar.active_category, SidebarCategory::Core);
    assert_eq!(connect_sidebar.active_view, WorkspaceView::Overview);
}

#[test]
fn test_navigation_icon_colors_resolve_resource_kinds_and_theme_foregrounds() {
    for (mode, appearance) in [
        (ThemeMode::Dark, WindowAppearance::Dark),
        (ThemeMode::Light, WindowAppearance::Light),
    ] {
        for accent in [AccentColor::Blue, AccentColor::Amber, AccentColor::Emerald] {
            let theme = OrbitTheme::resolve(
                mode,
                UiStyle::Flat,
                accent,
                SemanticColorsPreference::default(),
                appearance,
            );
            for view in [
                WorkspaceView::Deployments,
                WorkspaceView::Pods,
                WorkspaceView::Services,
                WorkspaceView::Overview,
            ] {
                assert_eq!(nav_item_icon_color(view, false, &theme), theme.text.muted);
                assert_eq!(nav_item_icon_color(view, true, &theme), theme.text.primary);
            }
        }
    }
}

#[test]
fn test_header_omits_redundant_kind_badge_for_resource_views() {
    for view in [
        WorkspaceView::Deployments,
        WorkspaceView::Pods,
        WorkspaceView::StatefulSets,
        WorkspaceView::DaemonSets,
        WorkspaceView::Jobs,
        WorkspaceView::CronJobs,
        WorkspaceView::Services,
        WorkspaceView::Ingresses,
        WorkspaceView::ConfigMaps,
        WorkspaceView::Secrets,
        WorkspaceView::PersistentVolumes,
        WorkspaceView::PersistentVolumeClaims,
        WorkspaceView::NetworkPolicies,
        WorkspaceView::Nodes,
        WorkspaceView::Namespaces,
    ] {
        assert!(
            !should_show_header_kind_badge(view),
            "homogeneous resource view {view:?} should not show redundant header kind badge"
        );
    }
}

#[test]
fn test_is_workspace_view_loading_tracks_active_view_status() {
    assert!(!is_workspace_view_loading(
        WorkspaceView::Deployments,
        WorkspaceLoadingFlags {
            overview: true,
            ..Default::default()
        },
    ));
    assert!(is_workspace_view_loading(
        WorkspaceView::Deployments,
        WorkspaceLoadingFlags {
            deployments: true,
            ..Default::default()
        },
    ));
    assert!(is_workspace_view_loading(
        WorkspaceView::Overview,
        WorkspaceLoadingFlags {
            overview: true,
            ..Default::default()
        },
    ));
    assert!(is_workspace_view_loading(
        WorkspaceView::Events,
        WorkspaceLoadingFlags {
            events: true,
            ..Default::default()
        },
    ));
    assert!(is_workspace_view_loading(
        WorkspaceView::PersistentVolumeClaims,
        WorkspaceLoadingFlags {
            persistent_volume_claims: true,
            ..Default::default()
        },
    ));
    assert!(is_workspace_view_loading(
        WorkspaceView::NetworkPolicies,
        WorkspaceLoadingFlags {
            network_policies: true,
            ..Default::default()
        },
    ));
}

#[test]
fn test_shell_chrome_removes_redundant_controls() {
    const {
        assert!(!ORBIT_SHELL_CHROME.show_activity_brand_badge);
        assert!(ORBIT_SHELL_CHROME.show_activity_settings_btn);
        assert!(!ORBIT_SHELL_CHROME.show_header_settings_btn);
        assert!(!ORBIT_SHELL_CHROME.show_footer_settings_btn);
        assert!(!ORBIT_SHELL_CHROME.show_footer_sidebar_width_debug);
        assert!(!ORBIT_SHELL_CHROME.show_header_breadcrumb);
        assert!(!ORBIT_SHELL_CHROME.show_footer_breadcrumb);
        assert!(!ORBIT_SHELL_CHROME.show_sidebar_panel_collapse_btn);
        assert!(ORBIT_SHELL_CHROME.show_header_sidebar_toggle_btn);
    }

    let mut sidebar = SidebarLayoutState::new();
    assert!(!sidebar.is_collapsed);

    // Ctrl+B / Cmd+B path
    sidebar.toggle_collapse();
    assert!(sidebar.is_collapsed);
    sidebar.toggle_collapse();
    assert!(!sidebar.is_collapsed);

    // Activity Bar active category click path
    let active_category = sidebar.active_category;
    sidebar.toggle_category(active_category);
    assert!(sidebar.is_collapsed);
    sidebar.toggle_category(active_category);
    assert!(!sidebar.is_collapsed);
}

#[test]
fn test_activity_bar_omits_brand_badge_and_keeps_settings() {
    const {
        assert!(!ORBIT_SHELL_CHROME.show_activity_brand_badge);
        assert!(ORBIT_SHELL_CHROME.show_activity_settings_btn);
    }

    assert!(!SidebarCategory::ALL.is_empty());

    let mut sidebar = SidebarLayoutState::new();
    let active_category = sidebar.active_category;
    sidebar.toggle_category(active_category);
    assert!(sidebar.is_collapsed);
    sidebar.toggle_category(active_category);
    assert!(!sidebar.is_collapsed);
}

#[test]
fn test_footer_omits_sidebar_width_debug_and_preserves_cluster_status() {
    const {
        assert!(!ORBIT_SHELL_CHROME.show_footer_sidebar_width_debug);
    }

    let mut state = ClusterSwitcherState::new();
    let disconnected = format_cluster_status(&state);
    assert_eq!(disconnected.pill_label, "Select Cluster");
    assert_eq!(disconnected.status_label, "Disconnected");
    assert_eq!(disconnected.tone, StatusTone::Muted);

    state.connection_state = ClusterConnectionState::Connected {
        cluster_id: "prod-ctx".to_string(),
        display_name: "Prod US".to_string(),
        k8s_version: Some("v1.31.2".to_string()),
    };
    let connected = format_cluster_status(&state);
    assert_eq!(connected.pill_label, "Prod US");
    assert_eq!(connected.status_label, "Connected");
    assert_eq!(connected.tone, StatusTone::Success);

    let mut sidebar = SidebarLayoutState::new();
    sidebar.toggle_collapse();
    assert!(sidebar.is_collapsed);
    sidebar.toggle_collapse();
    assert!(!sidebar.is_collapsed);

    sidebar.begin_resize();
    sidebar.update_resize_from_window_x(300.0);
    sidebar.end_resize();
    assert!(!sidebar.is_collapsed);
    assert_eq!(sidebar.panel_width, 300.0);
}

#[gpui::test]
fn test_status_tone_maps_to_aurora_light_and_dark_theme_tokens(cx: &mut gpui::TestAppContext) {
    use gpui::component::theme::{Theme as KitTheme, ThemeMode as KitMode};

    cx.update(|cx| {
        gpui::init(cx);

        for mode in [KitMode::Light, KitMode::Dark] {
            KitTheme::change(mode, None, cx);
            let kit = KitTheme::global(cx);
            assert_eq!(StatusTone::Muted.kit_color(kit), kit.muted_foreground);
            assert_eq!(StatusTone::Warning.kit_color(kit), kit.warning);
            assert_eq!(StatusTone::Success.kit_color(kit), kit.success);
            assert_eq!(StatusTone::Danger.kit_color(kit), kit.danger);
        }
    });
}

#[test]
fn test_render_footer_uses_orbit_ui_glass_status_bar() {
    let status_bar_src = include_str!("../shell/status_bar.rs");
    let render_idx = status_bar_src
        .find("fn render(")
        .expect("ShellStatusBarView::render must exist");
    let render_footer_body = &status_bar_src[render_idx..];

    assert!(
        render_footer_body.contains("GlassSurface::with_tier(GlassTier::Subtle)"),
        "ShellStatusBarView::render must render an orbit_ui GlassSurface bar"
    );
    assert!(
        !render_footer_body.contains("StatusBar::new()"),
        "ShellStatusBarView::render must no longer use gpui-kit StatusBar"
    );
    for preserved in [
        "presentation.pill_label",
        "presentation.status_label",
        "format!(\"• {ver}\")",
    ] {
        assert!(
            render_footer_body.contains(preserved),
            "render_footer must preserve `{preserved}`"
        );
    }
}

#[test]
fn test_apply_cluster_event_dispatches_overview_and_namespaces_on_connect_and_resets_on_unreachable()
 {
    use orbit_core::kubernetes::manager::ClusterSwitchOutcome;
    use orbit_core::kubernetes::models::{NamespaceInfo, UserProfileInfo};
    use orbit_core::kubernetes::overview::{ClusterOverallHealth, ClusterOverviewSummary};

    let mut switcher = ClusterSwitcherState::new();
    let mut sidebar = SidebarLayoutState::new();
    let mut config = OrbitConfig::default();
    config.update_selected_namespaces_for_cluster_view(
        "prod-ctx",
        WorkspaceView::Pods.id(),
        vec!["default".to_string(), "stale-ns".to_string()],
    );
    let mut resources = WorkspaceResourcesState::from_config(&config);

    let connect_event = ClusterBridgeEvent::ClusterConnected {
        generation: 0,
        outcome: ClusterSwitchOutcome {
            context_name: "prod-ctx".to_string(),
            healthy: true,
            k8s_version: Some("v1.31.1".to_string()),
            error_message: None,
        },
        clusters: vec![],
        profile: UserProfileInfo {
            active_context: Some("prod-ctx".to_string()),
            user_name: None,
            auth_type: "None".to_string(),
            cluster_name: Some("prod-cluster".to_string()),
            server_url: Some("https://10.0.0.10:6443".to_string()),
            kubeconfig_paths: vec![],
            k8s_version: Some("v1.31.1".to_string()),
        },
        reused_connection: false,
        evicted_cluster_id: None,
    };

    let cmds = apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        connect_event,
    );
    assert_eq!(
        cmds,
        vec![
            ClusterBridgeCommand::LoadOverview {
                cluster_id: "prod-ctx".to_string(),
                generation: 1,
            },
            ClusterBridgeCommand::LoadOverviewTelemetry {
                cluster_id: "prod-ctx".to_string(),
                generation: 2,
            },
            ClusterBridgeCommand::LoadNamespaces {
                cluster_id: "prod-ctx".to_string(),
                generation: 1,
            },
            ClusterBridgeCommand::LoadCrds {
                cluster_id: "prod-ctx".to_string(),
                generation: 1,
                force_refresh: false,
            },
        ]
    );
    assert_eq!(
        resources.overview.status,
        crate::state::OverviewLoadStatus::Loading
    );
    assert_eq!(resources.namespaces.status, NamespaceLoadStatus::Loading);

    let summary = ClusterOverviewSummary {
        k8s_version: Some("v1.31.1".to_string()),
        overall_health: ClusterOverallHealth::Healthy,
        ..Default::default()
    };
    let loaded_overview_cmds = apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::OverviewLoaded {
            cluster_id: "prod-ctx".to_string(),
            generation: 1,
            summary: summary.clone(),
        },
    );
    assert!(loaded_overview_cmds.is_empty());
    assert_eq!(resources.overview.summary, Some(summary));

    let loaded_ns_cmds = apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::NamespacesLoaded {
            cluster_id: "prod-ctx".to_string(),
            generation: 1,
            namespaces: vec![NamespaceInfo {
                name: "default".to_string(),
                status: "Active".to_string(),
                is_system: true,
                age: "1d".to_string(),
                labels: Default::default(),
                annotations: Default::default(),
                uid: "uid-default".to_string(),
                created: "2026-01-01T00:00:00Z".to_string(),
            }],
        },
    );
    assert_eq!(
        loaded_ns_cmds,
        vec![ClusterBridgeCommand::SaveNamespaceSelection {
            cluster_id: "prod-ctx".to_string(),
            view_id: WorkspaceView::Pods.id().to_string(),
            namespaces: vec!["default".to_string()],
        }]
    );
    assert_eq!(resources.namespaces.namespaces.len(), 1);

    let unreachable_cmds = apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ClusterUnreachable {
            generation: 0,
            outcome: ClusterSwitchOutcome {
                context_name: "prod-ctx".to_string(),
                healthy: false,
                k8s_version: None,
                error_message: Some("timeout".to_string()),
            },
            clusters: vec![],
            profile: UserProfileInfo {
                active_context: Some("prod-ctx".to_string()),
                user_name: None,
                auth_type: "None".to_string(),
                cluster_name: Some("prod-cluster".to_string()),
                server_url: Some("https://10.0.0.10:6443".to_string()),
                kubeconfig_paths: vec![],
                k8s_version: None,
            },
        },
    );
    assert!(unreachable_cmds.is_empty());
    assert!(resources.overview.summary.is_none());
    assert_eq!(
        resources.overview.status,
        crate::state::OverviewLoadStatus::Idle
    );
    assert!(resources.namespaces.namespaces.is_empty());
    assert_eq!(resources.namespaces.status, NamespaceLoadStatus::Idle);
    assert_eq!(
        resources
            .namespaces
            .selected_by_view
            .get("prod-ctx")
            .and_then(|views| views.get(WorkspaceView::Pods.id())),
        Some(&vec!["default".to_string()])
    );
}

#[test]
fn test_namespace_trigger_presentation_covers_loading_error_and_selection_counts() {
    use orbit_core::kubernetes::models::NamespaceInfo;

    let theme = OrbitTheme::from_config(&OrbitConfig::default(), WindowAppearance::Dark);
    let mut ns_state = NamespaceFilterState::default();

    ns_state.begin_load_for_cluster("prod-ctx");
    let loading_pres = namespace_trigger_presentation(&ns_state, Some(WorkspaceView::Pods), &theme);
    assert!(loading_pres.is_loading);
    assert!(!loading_pres.is_error);
    assert_eq!(loading_pres.label, "All Namespaces");
    assert_eq!(loading_pres.indicator_color, theme.semantic.warning.solid);

    ns_state.apply_failed("prod-ctx", 1, "forbidden".to_string());
    let error_pres = namespace_trigger_presentation(&ns_state, Some(WorkspaceView::Pods), &theme);
    assert!(error_pres.is_error);
    assert!(!error_pres.is_loading);
    assert_eq!(error_pres.indicator_color, theme.semantic.danger.solid);

    ns_state.apply_loaded(
        "prod-ctx",
        1,
        ["default", "payments", "monitoring"]
            .into_iter()
            .map(|name| NamespaceInfo {
                name: name.to_string(),
                status: "Active".to_string(),
                is_system: name != "payments",
                age: "1d".to_string(),
                labels: Default::default(),
                annotations: Default::default(),
                uid: format!("uid-{name}"),
                created: "2026-01-01T00:00:00Z".to_string(),
            })
            .collect(),
    );

    let all_pres = namespace_trigger_presentation(&ns_state, Some(WorkspaceView::Pods), &theme);
    assert_eq!(all_pres.label, "All Namespaces");
    assert!(!all_pres.is_filtered);
    assert_eq!(all_pres.indicator_color, theme.text.secondary);

    ns_state.toggle_namespace_for_view(WorkspaceView::Pods, "default");
    let single_pres = namespace_trigger_presentation(&ns_state, Some(WorkspaceView::Pods), &theme);
    assert_eq!(single_pres.label, "default");
    assert!(single_pres.is_filtered);
    assert_eq!(single_pres.indicator_color, theme.accent.accent);

    // Deployments remains All Namespaces while Pods is filtered
    let deployments_pres =
        namespace_trigger_presentation(&ns_state, Some(WorkspaceView::Deployments), &theme);
    assert_eq!(deployments_pres.label, "All Namespaces");
    assert!(!deployments_pres.is_filtered);

    ns_state.toggle_namespace_for_view(WorkspaceView::Pods, "payments");
    ns_state.toggle_namespace_for_view(WorkspaceView::Pods, "monitoring");
    let multi_pres = namespace_trigger_presentation(&ns_state, Some(WorkspaceView::Pods), &theme);
    assert_eq!(multi_pres.label, "default +2");
    assert!(multi_pres.is_filtered);
    assert_eq!(multi_pres.indicator_color, theme.accent.accent);
}

#[test]
fn test_select_view_deployments_triggers_load_when_connected_and_idle() {
    let mut switcher = ClusterSwitcherState::new();
    switcher.connection_state = ClusterConnectionState::Connected {
        cluster_id: "prod-ctx".to_string(),
        display_name: "Prod".to_string(),
        k8s_version: Some("v1.31.1".to_string()),
    };
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();

    // Navigating to Pods does not trigger Deployments load.
    assert!(matches!(
        select_workspace_view_with_state(
            &switcher,
            &mut sidebar,
            &mut resources,
            WorkspaceView::Pods
        ),
        Some(ClusterBridgeCommand::LoadPods { .. })
    ));
    assert_eq!(
        resources.deployments.status,
        crate::state::DeploymentsLoadStatus::Idle
    );
    assert_eq!(sidebar.active_view, WorkspaceView::Pods);

    // Navigating to Deployments while connected & Idle triggers LoadDeployments once.
    let cmd = select_workspace_view_with_state(
        &switcher,
        &mut sidebar,
        &mut resources,
        WorkspaceView::Deployments,
    );
    assert_eq!(
        cmd,
        Some(ClusterBridgeCommand::LoadDeployments {
            cluster_id: "prod-ctx".to_string(),
            generation: 1,
        })
    );
    assert_eq!(sidebar.active_view, WorkspaceView::Deployments);
    assert_eq!(
        resources.deployments.status,
        crate::state::DeploymentsLoadStatus::Loading
    );

    // Navigating away and back while already loading does not re-trigger.
    select_workspace_view_with_state(
        &switcher,
        &mut sidebar,
        &mut resources,
        WorkspaceView::Overview,
    );
    assert_eq!(
        select_workspace_view_with_state(
            &switcher,
            &mut sidebar,
            &mut resources,
            WorkspaceView::Deployments
        ),
        None
    );
}

#[test]
fn test_apply_cluster_event_resets_deployments_on_connect_and_disconnect() {
    use orbit_core::kubernetes::manager::ClusterSwitchOutcome;
    use orbit_core::kubernetes::models::UserProfileInfo;

    let mut switcher = ClusterSwitcherState::new();
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();

    // Connect while on Overview: DeploymentsState resets for cluster without eager load.
    let connect_event = ClusterBridgeEvent::ClusterConnected {
        generation: 0,
        outcome: ClusterSwitchOutcome {
            context_name: "prod-ctx".to_string(),
            healthy: true,
            k8s_version: Some("v1.31.1".to_string()),
            error_message: None,
        },
        clusters: vec![],
        profile: UserProfileInfo {
            active_context: Some("prod-ctx".to_string()),
            user_name: None,
            auth_type: "None".to_string(),
            cluster_name: Some("prod-cluster".to_string()),
            server_url: Some("https://10.0.0.10:6443".to_string()),
            kubeconfig_paths: vec![],
            k8s_version: Some("v1.31.1".to_string()),
        },
        reused_connection: false,
        evicted_cluster_id: None,
    };
    let cmds = apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        connect_event.clone(),
    );
    assert!(
        !cmds
            .iter()
            .any(|c| matches!(c, ClusterBridgeCommand::LoadDeployments { .. }))
    );
    assert_eq!(
        resources.deployments.cluster_id.as_deref(),
        Some("prod-ctx")
    );
    assert_eq!(
        resources.deployments.status,
        crate::state::DeploymentsLoadStatus::Idle
    );

    // Connect while already on Deployments: fires LoadDeployments eagerly.
    sidebar.select_view(WorkspaceView::Deployments);
    let cmds_on_deployments = apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        connect_event,
    );
    assert!(cmds_on_deployments.iter().any(|c| matches!(
        c,
        ClusterBridgeCommand::LoadDeployments { cluster_id, .. } if cluster_id == "prod-ctx"
    )));

    // Disconnect resets DeploymentsState.
    apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ClusterUnreachable {
            generation: 0,
            outcome: ClusterSwitchOutcome {
                context_name: "prod-ctx".to_string(),
                healthy: false,
                k8s_version: None,
                error_message: Some("timeout".to_string()),
            },
            clusters: vec![],
            profile: UserProfileInfo {
                active_context: Some("prod-ctx".to_string()),
                user_name: None,
                auth_type: "None".to_string(),
                cluster_name: None,
                server_url: None,
                kubeconfig_paths: vec![],
                k8s_version: None,
            },
        },
    );
    assert!(resources.deployments.cluster_id.is_none());
    assert_eq!(
        resources.deployments.status,
        crate::state::DeploymentsLoadStatus::Idle
    );
}

#[test]
fn test_apply_cluster_event_handles_deployments_loaded_and_failed() {
    use orbit_core::kubernetes::models::{DeploymentInfo, Replicas};

    let mut switcher = ClusterSwitcherState::new();
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();

    resources.deployments.begin_load_for_cluster("prod-ctx");
    let current_gen = resources.deployments.generation;

    let dep = DeploymentInfo {
        kind: "Deployment".to_string(),
        name: "api".to_string(),
        namespace: "default".to_string(),
        status: "Running".to_string(),
        conditions: None,
        replicas: Replicas {
            current: 2,
            desired: 2,
        },
        available: 2,
        up_to_date: 2,
        age: "1h".to_string(),
        images: vec!["api:v1".to_string()],
        containers: Vec::new(),
        strategy: Some("RollingUpdate".to_string()),
        min_ready_seconds: 0,
        revision_history: Some(10),
        labels: Default::default(),
        annotations: Default::default(),
        ports: vec![],
        paused: false,
    };

    // Stale generation ignored.
    apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::DeploymentsLoaded {
            cluster_id: "prod-ctx".to_string(),
            generation: current_gen + 10,
            deployments: vec![dep.clone()],
        },
    );
    assert!(resources.deployments.deployments.is_empty());

    // Matching generation updates state.
    apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::DeploymentsLoaded {
            cluster_id: "prod-ctx".to_string(),
            generation: current_gen,
            deployments: vec![dep],
        },
    );
    assert_eq!(
        resources.deployments.status,
        crate::state::DeploymentsLoadStatus::Loaded
    );
    assert_eq!(resources.deployments.deployments.len(), 1);

    // Refresh + failure updates error state.
    resources.deployments.begin_refresh();
    let refresh_gen = resources.deployments.generation;
    apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::DeploymentsLoadFailed {
            cluster_id: "prod-ctx".to_string(),
            generation: refresh_gen,
            message: "forbidden".to_string(),
        },
    );
    assert_eq!(
        resources.deployments.status,
        crate::state::DeploymentsLoadStatus::Error
    );
    assert_eq!(
        resources.deployments.error_message.as_deref(),
        Some("forbidden")
    );
}

#[test]
fn test_select_view_nodes_triggers_load_when_connected_and_idle() {
    let mut switcher = ClusterSwitcherState::new();
    switcher.connection_state = ClusterConnectionState::Connected {
        cluster_id: "prod-ctx".to_string(),
        display_name: "Prod".to_string(),
        k8s_version: Some("v1.31.1".to_string()),
    };
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();

    let cmd = select_workspace_view_with_state(
        &switcher,
        &mut sidebar,
        &mut resources,
        WorkspaceView::Nodes,
    );
    assert_eq!(
        cmd,
        Some(ClusterBridgeCommand::LoadNodes {
            cluster_id: "prod-ctx".to_string(),
            generation: 1,
        })
    );
    assert_eq!(sidebar.active_view, WorkspaceView::Nodes);
    assert_eq!(
        resources.nodes.status,
        crate::state::NodesLoadStatus::Loading
    );

    // Navigating away and back while already loading/loaded does not re-trigger.
    select_workspace_view_with_state(
        &switcher,
        &mut sidebar,
        &mut resources,
        WorkspaceView::Overview,
    );
    assert_eq!(
        select_workspace_view_with_state(
            &switcher,
            &mut sidebar,
            &mut resources,
            WorkspaceView::Nodes
        ),
        None
    );
}

#[test]
fn test_apply_cluster_event_resets_nodes_on_connect_and_disconnect() {
    use orbit_core::kubernetes::manager::ClusterSwitchOutcome;
    use orbit_core::kubernetes::models::UserProfileInfo;

    let mut switcher = ClusterSwitcherState::new();
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();

    let connect_event = ClusterBridgeEvent::ClusterConnected {
        generation: 0,
        outcome: ClusterSwitchOutcome {
            context_name: "prod-ctx".to_string(),
            healthy: true,
            k8s_version: Some("v1.31.1".to_string()),
            error_message: None,
        },
        clusters: vec![],
        profile: UserProfileInfo {
            active_context: Some("prod-ctx".to_string()),
            user_name: None,
            auth_type: "None".to_string(),
            cluster_name: Some("prod-cluster".to_string()),
            server_url: Some("https://10.0.0.10:6443".to_string()),
            kubeconfig_paths: vec![],
            k8s_version: Some("v1.31.1".to_string()),
        },
        reused_connection: false,
        evicted_cluster_id: None,
    };

    // Connect while on Overview: NodesState resets without eager LoadNodes.
    let cmds = apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        connect_event.clone(),
    );
    assert!(
        !cmds
            .iter()
            .any(|c| matches!(c, ClusterBridgeCommand::LoadNodes { .. }))
    );
    assert_eq!(resources.nodes.cluster_id.as_deref(), Some("prod-ctx"));
    assert_eq!(resources.nodes.status, crate::state::NodesLoadStatus::Idle);

    // Connect while already on Nodes: fires LoadNodes eagerly.
    sidebar.select_view(WorkspaceView::Nodes);
    let cmds_on_nodes = apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        connect_event,
    );
    assert!(cmds_on_nodes.iter().any(|c| matches!(
        c,
        ClusterBridgeCommand::LoadNodes { cluster_id, .. } if cluster_id == "prod-ctx"
    )));

    // Disconnect resets NodesState.
    apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ClusterUnreachable {
            generation: 0,
            outcome: ClusterSwitchOutcome {
                context_name: "prod-ctx".to_string(),
                healthy: false,
                k8s_version: None,
                error_message: Some("timeout".to_string()),
            },
            clusters: vec![],
            profile: UserProfileInfo {
                active_context: Some("prod-ctx".to_string()),
                user_name: None,
                auth_type: "None".to_string(),
                cluster_name: None,
                server_url: None,
                kubeconfig_paths: vec![],
                k8s_version: None,
            },
        },
    );
    assert!(resources.nodes.cluster_id.is_none());
    assert_eq!(resources.nodes.status, crate::state::NodesLoadStatus::Idle);
}

#[test]
fn test_apply_cluster_event_handles_nodes_loaded_and_failed() {
    use orbit_core::kubernetes::models::NodeInfo;

    let mut switcher = ClusterSwitcherState::new();
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();

    resources.nodes.begin_load_for_cluster("prod-ctx");
    let current_gen = resources.nodes.generation;

    let node = NodeInfo {
        name: "node-1".to_string(),
        status: "Ready".to_string(),
        role: "control-plane".to_string(),
        version: "v1.31.1".to_string(),
        cpu_pct: 12.5,
        cpu_used: "1".to_string(),
        cpu_total: "8".to_string(),
        mem_pct: 25.0,
        mem_used: "8".to_string(),
        mem_total: "32".to_string(),
        pods_count: 15,
        pods_limit: 110,
        uptime: "10d".to_string(),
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
    };

    // Stale generation ignored.
    apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::NodesLoaded {
            cluster_id: "prod-ctx".to_string(),
            generation: current_gen + 10,
            nodes: vec![node.clone()],
        },
    );
    assert!(resources.nodes.nodes.is_empty());

    // Matching generation updates state.
    apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::NodesLoaded {
            cluster_id: "prod-ctx".to_string(),
            generation: current_gen,
            nodes: vec![node],
        },
    );
    assert_eq!(
        resources.nodes.status,
        crate::state::NodesLoadStatus::Loaded
    );
    assert_eq!(resources.nodes.nodes.len(), 1);

    // Refresh + failure updates error state.
    resources.nodes.begin_refresh();
    let refresh_gen = resources.nodes.generation;
    apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::NodesLoadFailed {
            cluster_id: "prod-ctx".to_string(),
            generation: refresh_gen,
            message: "forbidden".to_string(),
        },
    );
    assert_eq!(resources.nodes.status, crate::state::NodesLoadStatus::Error);
    assert_eq!(resources.nodes.error_message.as_deref(), Some("forbidden"));
}

#[test]
fn test_select_view_namespaces_triggers_load_only_when_needed() {
    let mut switcher = ClusterSwitcherState::new();
    switcher.connection_state = ClusterConnectionState::Connected {
        cluster_id: "prod-ctx".to_string(),
        display_name: "prod".to_string(),
        k8s_version: Some("v1.31.1".to_string()),
    };
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();

    let cmd = select_workspace_view_with_state(
        &switcher,
        &mut sidebar,
        &mut resources,
        WorkspaceView::Namespaces,
    );
    assert_eq!(
        cmd,
        Some(ClusterBridgeCommand::LoadNamespaces {
            cluster_id: "prod-ctx".to_string(),
            generation: 1,
        })
    );
    assert_eq!(sidebar.active_view, WorkspaceView::Namespaces);

    // Navigating away and back while Loading returns None.
    select_workspace_view_with_state(
        &switcher,
        &mut sidebar,
        &mut resources,
        WorkspaceView::Overview,
    );
    assert!(
        select_workspace_view_with_state(
            &switcher,
            &mut sidebar,
            &mut resources,
            WorkspaceView::Namespaces,
        )
        .is_none()
    );

    // Loaded state also does not re-trigger LoadNamespaces on view switch.
    resources.namespaces.apply_loaded("prod-ctx", 1, Vec::new());
    assert!(
        select_workspace_view_with_state(
            &switcher,
            &mut sidebar,
            &mut resources,
            WorkspaceView::Namespaces,
        )
        .is_none()
    );
}

#[test]
fn test_apply_cluster_event_resets_namespaces_view_selection_on_connect_and_disconnect() {
    use orbit_core::kubernetes::manager::ClusterSwitchOutcome;
    use orbit_core::kubernetes::models::UserProfileInfo;

    let mut switcher = ClusterSwitcherState::new();
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();

    resources.namespaces_view.table.selected_row_key = Some("default".into());
    apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ClusterConnected {
            generation: 0,
            outcome: ClusterSwitchOutcome {
                context_name: "prod-ctx".to_string(),
                healthy: true,
                k8s_version: Some("v1.31.1".to_string()),
                error_message: None,
            },
            clusters: vec![],
            profile: UserProfileInfo {
                active_context: Some("prod-ctx".to_string()),
                user_name: None,
                auth_type: "None".to_string(),
                cluster_name: Some("prod-cluster".to_string()),
                server_url: Some("https://10.0.0.10:6443".to_string()),
                kubeconfig_paths: vec![],
                k8s_version: Some("v1.31.1".to_string()),
            },
            reused_connection: false,
            evicted_cluster_id: None,
        },
    );
    assert!(resources.namespaces_view.table.selected_row_key.is_none());

    resources.namespaces_view.table.selected_row_key = Some("kube-system".into());
    apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ClusterUnreachable {
            generation: 0,
            outcome: ClusterSwitchOutcome {
                context_name: "prod-ctx".to_string(),
                healthy: false,
                k8s_version: None,
                error_message: Some("timeout".to_string()),
            },
            clusters: vec![],
            profile: UserProfileInfo {
                active_context: Some("prod-ctx".to_string()),
                user_name: None,
                auth_type: "None".to_string(),
                cluster_name: Some("prod-cluster".to_string()),
                server_url: Some("https://10.0.0.10:6443".to_string()),
                kubeconfig_paths: vec![],
                k8s_version: None,
            },
        },
    );
    assert!(resources.namespaces_view.table.selected_row_key.is_none());
}

#[test]
fn test_selecting_events_view_triggers_load_once_when_idle() {
    let mut switcher = ClusterSwitcherState::new();
    switcher.connection_state = ClusterConnectionState::Connected {
        cluster_id: "prod-ctx".to_string(),
        display_name: "prod".to_string(),
        k8s_version: Some("v1.31.1".to_string()),
    };
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();

    let cmd = select_workspace_view_with_state(
        &switcher,
        &mut sidebar,
        &mut resources,
        WorkspaceView::Events,
    );
    assert_eq!(
        cmd,
        Some(ClusterBridgeCommand::LoadEvents {
            cluster_id: "prod-ctx".to_string(),
            generation: 1,
        })
    );
    assert_eq!(sidebar.active_view, WorkspaceView::Events);
    assert_eq!(
        resources.events.status,
        crate::state::EventsLoadStatus::Loading
    );

    // Navigating away and back while Loading returns None.
    select_workspace_view_with_state(
        &switcher,
        &mut sidebar,
        &mut resources,
        WorkspaceView::Overview,
    );
    assert!(
        select_workspace_view_with_state(
            &switcher,
            &mut sidebar,
            &mut resources,
            WorkspaceView::Events,
        )
        .is_none()
    );

    // Loaded state also does not re-trigger LoadEvents on view switch.
    resources.events.apply_loaded("prod-ctx", 1, Vec::new());
    assert!(
        select_workspace_view_with_state(
            &switcher,
            &mut sidebar,
            &mut resources,
            WorkspaceView::Events,
        )
        .is_none()
    );
}

#[test]
fn test_cluster_connected_on_events_view_triggers_load_events_and_disconnect_resets() {
    use orbit_core::kubernetes::manager::ClusterSwitchOutcome;
    use orbit_core::kubernetes::models::UserProfileInfo;

    let mut switcher = ClusterSwitcherState::new();
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();

    // When active view is Overview, ClusterConnected resets EventsState to Idle without loading.
    let cmds_overview = apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ClusterConnected {
            generation: 0,
            outcome: ClusterSwitchOutcome {
                context_name: "ctx-a".to_string(),
                healthy: true,
                k8s_version: Some("v1.31.1".to_string()),
                error_message: None,
            },
            clusters: vec![],
            profile: UserProfileInfo {
                active_context: Some("ctx-a".to_string()),
                user_name: None,
                auth_type: "None".to_string(),
                cluster_name: Some("cluster-a".to_string()),
                server_url: Some("https://10.0.0.10:6443".to_string()),
                kubeconfig_paths: vec![],
                k8s_version: Some("v1.31.1".to_string()),
            },
            reused_connection: false,
            evicted_cluster_id: None,
        },
    );
    assert!(
        !cmds_overview
            .iter()
            .any(|c| matches!(c, ClusterBridgeCommand::LoadEvents { .. }))
    );
    assert_eq!(resources.events.cluster_id.as_deref(), Some("ctx-a"));
    assert_eq!(
        resources.events.status,
        crate::state::EventsLoadStatus::Idle
    );

    // When active view is Events, ClusterConnected emits LoadEvents.
    sidebar.select_view(WorkspaceView::Events);
    let cmds_events = apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ClusterConnected {
            generation: 0,
            outcome: ClusterSwitchOutcome {
                context_name: "ctx-b".to_string(),
                healthy: true,
                k8s_version: Some("v1.31.1".to_string()),
                error_message: None,
            },
            clusters: vec![],
            profile: UserProfileInfo {
                active_context: Some("ctx-b".to_string()),
                user_name: None,
                auth_type: "None".to_string(),
                cluster_name: Some("cluster-b".to_string()),
                server_url: Some("https://10.0.0.11:6443".to_string()),
                kubeconfig_paths: vec![],
                k8s_version: Some("v1.31.1".to_string()),
            },
            reused_connection: false,
            evicted_cluster_id: None,
        },
    );
    assert!(cmds_events.iter().any(|c| matches!(
        c,
        ClusterBridgeCommand::LoadEvents { cluster_id, .. } if cluster_id == "ctx-b"
    )));
    assert_eq!(
        resources.events.status,
        crate::state::EventsLoadStatus::Loading
    );

    // ClusterUnreachable resets EventsState for disconnected state.
    apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ClusterUnreachable {
            generation: 0,
            outcome: ClusterSwitchOutcome {
                context_name: "ctx-b".to_string(),
                healthy: false,
                k8s_version: None,
                error_message: Some("timeout".to_string()),
            },
            clusters: vec![],
            profile: UserProfileInfo {
                active_context: Some("ctx-b".to_string()),
                user_name: None,
                auth_type: "None".to_string(),
                cluster_name: Some("cluster-b".to_string()),
                server_url: Some("https://10.0.0.11:6443".to_string()),
                kubeconfig_paths: vec![],
                k8s_version: None,
            },
        },
    );
    assert!(resources.events.cluster_id.is_none());
    assert_eq!(
        resources.events.status,
        crate::state::EventsLoadStatus::Idle
    );
    assert!(resources.events.events.is_empty());
}

#[gpui::test]
fn test_context_menu_key_handling_and_dropdown_mutual_exclusion(cx: &mut gpui::TestAppContext) {
    use std::cell::Cell;
    use std::rc::Rc;

    use crate::components::ContextMenuItem;

    let config = OrbitConfig::default();
    let initial_theme = OrbitTheme::from_config(&config, WindowAppearance::Dark);
    let options = OrbitShell::window_options_for_theme(
        gpui::Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            gpui::size(px(1280.0), px(800.0)),
        ),
        &initial_theme,
    );
    let config_for_window = config.clone();

    let (window, view) = cx
        .update(|cx| {
            gpui::init(cx);
            gpui::open_window(options, cx, move |window, cx| {
                let resolved_theme =
                    OrbitTheme::from_config(&config_for_window, window.appearance());
                apply_theme(resolved_theme, window, cx);
                cx.new(|cx| OrbitShell::new_for_test(&config_for_window, window, cx))
            })
        })
        .expect("failed to open OrbitShell test window");

    let activated = Rc::new(Cell::new(0u32));
    let activated_copy = Rc::clone(&activated);
    let activated_refresh = Rc::clone(&activated);

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                view.update(cx, |shell, cx| {
                    shell.state.dropdown_open = true;
                    shell.resources.namespaces.open_dropdown_for(&WorkspaceTab::View(WorkspaceView::Pods).tab_id());
                    shell.open_context_menu(
                        gpui::point(px(20.0), px(30.0)),
                        vec![
                            ContextMenuEntry::Item(
                                ContextMenuItem::new("copy", "Copy")
                                    .on_select(move |_, _| activated_copy.set(1)),
                            ),
                            ContextMenuEntry::Separator,
                            ContextMenuEntry::Item(
                                ContextMenuItem::new("refresh", "Refresh")
                                    .on_select(move |_, _| activated_refresh.set(2)),
                            ),
                        ],
                        window,
                        cx,
                    );
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        let shell = view.read(cx);
        assert!(!shell.state.dropdown_open);
        assert!(!shell.resources.namespaces.is_dropdown_open());
        assert!(shell.context_menu.is_open);
    });

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                window.dispatch_keystroke(gpui::Keystroke::parse("down").expect("keystroke"), cx);
                window.dispatch_keystroke(gpui::Keystroke::parse("down").expect("keystroke"), cx);
                window.dispatch_keystroke(gpui::Keystroke::parse("up").expect("keystroke"), cx);
                window.dispatch_keystroke(gpui::Keystroke::parse("enter").expect("keystroke"), cx);
            })
            .expect("window update");
    });
    cx.run_until_parked();

    assert_eq!(activated.get(), 1);
    cx.update(|cx| {
        assert!(!view.read(cx).context_menu.is_open);
    });

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                view.update(cx, |shell, cx| {
                    shell.open_context_menu(
                        gpui::point(px(20.0), px(30.0)),
                        vec![ContextMenuEntry::Item(ContextMenuItem::new("copy", "Copy"))],
                        window,
                        cx,
                    );
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                window.dispatch_keystroke(gpui::Keystroke::parse("escape").expect("keystroke"), cx);
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        assert!(!view.read(cx).context_menu.is_open);
    });
}

#[test]
fn test_resource_row_context_menu_builders_include_actions_separators_and_danger_items() {
    use orbit_core::kubernetes::models::{
        DeploymentInfo, EventInfo, NamespaceInfo, NodeInfo, Replicas,
    };

    let deployment = DeploymentInfo {
        kind: "Deployment".to_string(),
        name: "api-server".to_string(),
        namespace: "prod".to_string(),
        status: "Running".to_string(),
        conditions: None,
        replicas: Replicas {
            current: 2,
            desired: 2,
        },
        available: 2,
        up_to_date: 2,
        age: "1d".to_string(),
        images: Vec::new(),
        containers: Vec::new(),
        strategy: None,
        min_ready_seconds: 0,
        revision_history: None,
        labels: Default::default(),
        annotations: Default::default(),
        ports: Vec::new(),
        paused: false,
    };
    let dep_entries = views::deployments::build_deployment_context_menu_entries(
        &deployment,
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
    );
    assert!(
        dep_entries
            .iter()
            .any(|e| matches!(e, ContextMenuEntry::Separator))
    );
    assert!(dep_entries.iter().any(|e| matches!(
        e,
        ContextMenuEntry::Item(item) if item.id.as_ref() == "scale" && !item.disabled
    )));
    assert!(dep_entries.iter().any(|e| matches!(
        e,
        ContextMenuEntry::Item(item) if item.id.as_ref() == "restart" && !item.disabled
    )));
    assert!(dep_entries.iter().any(|e| matches!(
        e,
        ContextMenuEntry::Item(item) if item.id.as_ref() == "copy-name" && !item.disabled
    )));
    assert!(dep_entries.iter().any(|e| matches!(
        e,
        ContextMenuEntry::Item(item) if item.id.as_ref() == "filter-namespace" && !item.disabled
    )));
    assert!(dep_entries.iter().any(|e| matches!(
        e,
        ContextMenuEntry::Item(item) if item.id.as_ref() == "view-details" && !item.disabled
    )));
    assert!(dep_entries.iter().any(|e| matches!(
        e,
        ContextMenuEntry::Item(item) if item.id.as_ref() == "view-yaml" && !item.disabled
    )));
    assert!(dep_entries.iter().any(|e| matches!(
            e,
            ContextMenuEntry::Item(item) if item.id.as_ref() == "delete-deployment" && item.danger && !item.disabled
        )));

    let node = NodeInfo {
        name: "worker-01".to_string(),
        status: "Ready".to_string(),
        role: "worker".to_string(),
        version: "v1.30.0".to_string(),
        cpu_pct: 20.0,
        cpu_used: "1".to_string(),
        cpu_total: "4".to_string(),
        mem_pct: 30.0,
        mem_used: "2Gi".to_string(),
        mem_total: "8Gi".to_string(),
        pods_count: 5,
        pods_limit: 110,
        uptime: "5d".to_string(),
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
    };
    let node_entries = views::nodes::build_node_context_menu_entries(
        &node,
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
    );
    assert!(
        node_entries
            .iter()
            .any(|e| matches!(e, ContextMenuEntry::Separator))
    );
    assert!(node_entries.iter().any(|e| matches!(
        e,
        ContextMenuEntry::Item(item) if item.id.as_ref() == "copy-name" && !item.disabled
    )));
    assert!(node_entries.iter().any(|e| matches!(
        e,
        ContextMenuEntry::Item(item) if item.id.as_ref() == "view-details" && !item.disabled
    )));
    assert!(node_entries.iter().any(|e| matches!(
        e,
        ContextMenuEntry::Item(item) if item.id.as_ref() == "view-yaml" && !item.disabled
    )));
    assert!(node_entries.iter().any(|e| matches!(
            e,
            ContextMenuEntry::Item(item) if item.id.as_ref() == "delete-node" && item.danger && !item.disabled
        )));

    let ns = NamespaceInfo {
        name: "kube-system".to_string(),
        status: "Active".to_string(),
        is_system: true,
        age: "10d".to_string(),
        labels: Default::default(),
        annotations: Default::default(),
        uid: "uid-kube-system".to_string(),
        created: String::new(),
    };
    let ns_entries = views::namespaces::build_namespace_context_menu_entries(
        &ns,
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
    );
    assert!(
        ns_entries
            .iter()
            .any(|e| matches!(e, ContextMenuEntry::Separator))
    );
    assert!(!ns_entries.iter().any(|e| matches!(
        e,
        ContextMenuEntry::Item(item) if item.id.as_ref() == "filter-namespace"
    )));
    assert!(ns_entries.iter().any(|e| matches!(
        e,
        ContextMenuEntry::Item(item) if item.id.as_ref() == "view-details" && !item.disabled
    )));
    assert!(ns_entries.iter().any(|e| matches!(
        e,
        ContextMenuEntry::Item(item) if item.id.as_ref() == "view-yaml" && !item.disabled
    )));
    assert!(ns_entries.iter().any(|e| matches!(
            e,
            ContextMenuEntry::Item(item) if item.id.as_ref() == "delete-namespace" && item.danger && !item.disabled
        )));

    let ev = EventInfo {
        uid: "ev-1".to_string(),
        name: "api-server-abc.12345".to_string(),
        time: "2m".to_string(),
        r#type: "Normal".to_string(),
        reason: "ScalingReplicaSet".to_string(),
        object_name: "api-server-abc".to_string(),
        object_kind: "Deployment".to_string(),
        message: "Scaled up replica set".to_string(),
        namespace: "prod".to_string(),
        source: "deployment-controller".to_string(),
        first_seen: String::new(),
        last_seen: String::new(),
        count: 1,
        labels: Default::default(),
        annotations: Default::default(),
    };
    let ev_entries = views::events::build_event_context_menu_entries(
        &ev,
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
    );
    assert!(
        ev_entries
            .iter()
            .any(|e| matches!(e, ContextMenuEntry::Separator))
    );
    assert!(ev_entries.iter().any(|e| matches!(
        e,
        ContextMenuEntry::Item(item) if item.id.as_ref() == "copy-object" && !item.disabled
    )));
    assert!(ev_entries.iter().any(|e| matches!(
        e,
        ContextMenuEntry::Item(item) if item.id.as_ref() == "copy-message" && !item.disabled
    )));
    assert!(ev_entries.iter().any(|e| matches!(
        e,
        ContextMenuEntry::Item(item) if item.id.as_ref() == "view-details" && !item.disabled
    )));
    assert!(ev_entries.iter().any(|e| matches!(
        e,
        ContextMenuEntry::Item(item) if item.id.as_ref() == "view-yaml" && !item.disabled
    )));
    assert!(ev_entries.iter().any(|e| matches!(
            e,
            ContextMenuEntry::Item(item) if item.id.as_ref() == "delete-event" && item.danger && !item.disabled
        )));
}

#[test]
fn test_resource_drawer_dismissal_preserves_table_selection_and_filters() {
    let mut deployments = DeploymentsState::default();
    deployments.table.selected_row_key = Some("default/api".to_string());
    deployments.table.toggle_sort("name");
    let mut namespaces = NamespaceFilterState::default();
    namespaces.begin_load_for_cluster("c1");
    namespaces.toggle_namespace_for_view(WorkspaceView::Deployments, "default");

    let mut drawer = ResourceDrawerState::default();
    let _ = drawer.open_or_switch(
        Some("c1"),
        ResourceDrawerTarget::Deployment {
            name: "api".to_string(),
            namespace: "default".to_string(),
        },
        ResourceDrawerTabId::Overview,
    );
    assert!(drawer.is_open);

    drawer.close();
    assert!(!drawer.is_open);
    assert_eq!(
        deployments.table.selected_row_key.as_deref(),
        Some("default/api")
    );
    assert!(deployments.table.sort.is_some());
    assert_eq!(
        namespaces
            .view_filter(WorkspaceView::Deployments)
            .active_selection(),
        &["default".to_string()]
    );
}

#[test]
fn test_workspace_view_change_and_cluster_disconnect_close_drawer() {
    let mut drawer = ResourceDrawerState::default();
    let _ = drawer.open_or_switch(
        Some("c1"),
        ResourceDrawerTarget::Node {
            name: "node-1".to_string(),
        },
        ResourceDrawerTabId::Yaml,
    );
    let gen_open = drawer.yaml_generation;
    assert!(drawer.is_open);

    // Simulate disconnect / unreachable event
    apply_drawer_lifecycle_for_event(
        &mut drawer,
        &ClusterBridgeEvent::ConnectionError {
            generation: 0,
            cluster_id: Some("c1".to_string()),
            message: "lost connection".to_string(),
            clusters: Vec::new(),
        },
    );
    assert!(!drawer.is_open);
    assert!(drawer.target.is_none());
    assert!(drawer.yaml_generation > gen_open);

    // Reopen and simulate view switch reset
    let _ = drawer.open_or_switch(
        Some("c1"),
        ResourceDrawerTarget::Namespace {
            name: "default".to_string(),
        },
        ResourceDrawerTabId::Overview,
    );
    let gen_reopen = drawer.yaml_generation;
    assert!(drawer.is_open);
    drawer.reset_for_context_change();
    assert!(!drawer.is_open);
    assert!(drawer.yaml_generation > gen_reopen);
}

#[test]
fn test_select_workspace_view_opens_and_deduplicates_tabs_and_triggers_load() {
    let mut state = ClusterSwitcherState::new();
    state.connection_state = ClusterConnectionState::Connected {
        cluster_id: "c1".to_string(),
        display_name: "c1".to_string(),
        k8s_version: None,
    };
    state.active_cluster_id = Some("c1".to_string());
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();
    let mut tabs = WorkspaceTabsState::new();
    tabs.activate_cluster("c1");

    let cmds1 = select_workspace_view_with_tabs(
        &state,
        &mut sidebar,
        &mut resources,
        &mut tabs,
        WorkspaceView::Deployments,
    );
    assert!(cmds1.iter().any(|c| matches!(
        c,
        ClusterBridgeCommand::LoadDeployments { cluster_id, .. } if cluster_id == "c1"
    )));
    assert!(
        cmds1
            .iter()
            .any(|c| matches!(c, ClusterBridgeCommand::SaveWorkspaceTabs { .. }))
    );

    let cmds2 = select_workspace_view_with_tabs(
        &state,
        &mut sidebar,
        &mut resources,
        &mut tabs,
        WorkspaceView::Nodes,
    );
    assert!(cmds2.iter().any(|c| matches!(
        c,
        ClusterBridgeCommand::LoadNodes { cluster_id, .. } if cluster_id == "c1"
    )));

    let _ = select_workspace_view_with_tabs(
        &state,
        &mut sidebar,
        &mut resources,
        &mut tabs,
        WorkspaceView::Deployments,
    );

    assert_eq!(
        tabs.open_views(),
        vec![
            WorkspaceView::Overview,
            WorkspaceView::Deployments,
            WorkspaceView::Nodes,
        ]
    );
    assert_eq!(tabs.active_view(), Some(WorkspaceView::Deployments));
    assert_eq!(sidebar.active_view, WorkspaceView::Deployments);
}

#[test]
fn test_cluster_connected_restores_per_cluster_tabs_and_loads_active_view() {
    let mut config = OrbitConfig::default();
    config.update_workspace_tabs_for_cluster(
        "c1",
        vec![
            WorkspaceView::Overview.id().to_string(),
            WorkspaceView::Deployments.id().to_string(),
        ],
        Some(WorkspaceView::Deployments.id().to_string()),
    );

    let mut state = ClusterSwitcherState::new();
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();
    let mut tabs = WorkspaceTabsState::from_config(&config);

    let cmds_a = apply_cluster_event_with_tabs(
        &mut state,
        &mut sidebar,
        &mut resources,
        &mut tabs,
        ClusterBridgeEvent::ClusterConnected {
            generation: 0,
            outcome: orbit_core::kubernetes::manager::ClusterSwitchOutcome {
                context_name: "c1".to_string(),
                healthy: true,
                error_message: None,
                k8s_version: Some("v1.30.0".to_string()),
            },
            clusters: Vec::new(),
            profile: orbit_core::kubernetes::models::UserProfileInfo {
                active_context: Some("c1".to_string()),
                user_name: None,
                auth_type: "None".to_string(),
                cluster_name: Some("c1".to_string()),
                server_url: None,
                kubeconfig_paths: vec![],
                k8s_version: Some("v1.30.0".to_string()),
            },
            reused_connection: false,
            evicted_cluster_id: None,
        },
    );

    assert_eq!(sidebar.active_view, WorkspaceView::Deployments);
    assert_eq!(tabs.active_view(), Some(WorkspaceView::Deployments));
    assert!(cmds_a.iter().any(|c| matches!(
        c,
        ClusterBridgeCommand::LoadDeployments { cluster_id, .. } if cluster_id == "c1"
    )));

    // Switch to cluster c2 (never visited -> defaults to Overview)
    let _ = apply_cluster_event_with_tabs(
        &mut state,
        &mut sidebar,
        &mut resources,
        &mut tabs,
        ClusterBridgeEvent::ClusterConnected {
            generation: 0,
            outcome: orbit_core::kubernetes::manager::ClusterSwitchOutcome {
                context_name: "c2".to_string(),
                healthy: true,
                error_message: None,
                k8s_version: Some("v1.30.0".to_string()),
            },
            clusters: Vec::new(),
            profile: orbit_core::kubernetes::models::UserProfileInfo {
                active_context: Some("c2".to_string()),
                user_name: None,
                auth_type: "None".to_string(),
                cluster_name: Some("c2".to_string()),
                server_url: None,
                kubeconfig_paths: vec![],
                k8s_version: Some("v1.30.0".to_string()),
            },
            reused_connection: false,
            evicted_cluster_id: None,
        },
    );
    assert_eq!(sidebar.active_view, WorkspaceView::Overview);
    assert_eq!(tabs.open_views(), vec![WorkspaceView::Overview]);
}

#[test]
fn test_tab_keyboard_shortcuts_cycle_and_close_tabs() {
    let mut state = ClusterSwitcherState::new();
    state.connection_state = ClusterConnectionState::Connected {
        cluster_id: "c1".to_string(),
        display_name: "c1".to_string(),
        k8s_version: None,
    };
    state.active_cluster_id = Some("c1".to_string());
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();
    let mut tabs = WorkspaceTabsState::new();
    tabs.activate_cluster("c1");
    tabs.open_tab(WorkspaceView::Deployments);
    tabs.open_tab(WorkspaceView::Nodes);
    tabs.set_active_tab(WorkspaceView::Overview);
    sidebar.sync_for_view(tabs.active_view());

    // Ctrl+Tab -> Deployments
    let (handled, _) = handle_tab_shortcut_with_state(
        &state,
        &mut sidebar,
        &mut resources,
        &mut tabs,
        "tab",
        KeyShortcutModifiers {
            ctrl: true,
            shift: false,
            platform: false,
        },
    );
    assert!(handled);
    assert_eq!(tabs.active_view(), Some(WorkspaceView::Deployments));
    assert_eq!(sidebar.active_view, WorkspaceView::Deployments);

    // Ctrl+Shift+Tab -> Overview
    let (handled, _) = handle_tab_shortcut_with_state(
        &state,
        &mut sidebar,
        &mut resources,
        &mut tabs,
        "tab",
        KeyShortcutModifiers {
            ctrl: true,
            shift: true,
            platform: false,
        },
    );
    assert!(handled);
    assert_eq!(tabs.active_view(), Some(WorkspaceView::Overview));

    // Ctrl+W -> closes Overview, activates Deployments
    let (handled, _) = handle_tab_shortcut_with_state(
        &state,
        &mut sidebar,
        &mut resources,
        &mut tabs,
        "w",
        KeyShortcutModifiers {
            ctrl: true,
            shift: false,
            platform: false,
        },
    );
    assert!(handled);
    assert_eq!(
        tabs.open_views(),
        vec![WorkspaceView::Deployments, WorkspaceView::Nodes]
    );
    assert_eq!(tabs.active_view(), Some(WorkspaceView::Deployments));

    // Close remaining two tabs
    for _ in 0..2 {
        let _ = handle_tab_shortcut_with_state(
            &state,
            &mut sidebar,
            &mut resources,
            &mut tabs,
            "w",
            KeyShortcutModifiers {
                ctrl: false,
                shift: false,
                platform: true,
            },
        );
    }
    assert!(tabs.open_tabs().is_empty());
    assert_eq!(tabs.active_view(), None);
    assert!(!tabs.is_bar_visible(true));
}

fn make_test_pod(name: &str, namespace: &str) -> orbit_core::kubernetes::models::PodInfo {
    orbit_core::kubernetes::models::PodInfo {
        name: name.to_string(),
        namespace: namespace.to_string(),
        status: "Running".to_string(),
        age: "5m".to_string(),
        cpu: Some("50m".to_string()),
        memory: Some("64Mi".to_string()),
        cpu_cores: Some(0.05),
        memory_bytes: Some(67_108_864.0),
        cpu_pct: None,
        memory_pct: None,
        node: Some("node-1".to_string()),
        restarts: 0,
        images: vec!["nginx:latest".to_string()],
        labels: Default::default(),
        annotations: Default::default(),
        ip: Some("10.0.0.5".to_string()),
        node_ip: Some("192.168.1.5".to_string()),
        controlled_by: None,
        qos_class: Some("Burstable".to_string()),
        containers: vec![],
    }
}

#[test]
fn test_selecting_pods_view_triggers_load_pods_command() {
    let mut state = ClusterSwitcherState::new();
    state.connection_state = ClusterConnectionState::Connected {
        cluster_id: "prod-ctx".to_string(),
        display_name: "Prod".to_string(),
        k8s_version: None,
    };
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();
    let mut tabs = WorkspaceTabsState::default();
    tabs.activate_cluster("prod-ctx");

    let cmds = select_workspace_view_with_tabs(
        &state,
        &mut sidebar,
        &mut resources,
        &mut tabs,
        WorkspaceView::Pods,
    );
    assert_eq!(tabs.active_view(), Some(WorkspaceView::Pods));
    assert!(cmds.iter().any(|c| matches!(
        c,
        ClusterBridgeCommand::LoadPods { cluster_id, generation: 1 } if cluster_id == "prod-ctx"
    )));

    // Connecting while already on WorkspaceView::Pods also dispatches LoadPods.
    let mut resources_on_connect = WorkspaceResourcesState::default();
    let connect_cmds = apply_cluster_event_with_workspace(
        &mut state,
        &mut sidebar,
        &mut resources_on_connect,
        ClusterBridgeEvent::ClusterConnected {
            generation: 0,
            outcome: orbit_core::kubernetes::manager::ClusterSwitchOutcome {
                context_name: "prod-ctx".to_string(),
                healthy: true,
                k8s_version: Some("v1.31.2".to_string()),
                error_message: None,
            },
            clusters: vec![],
            profile: orbit_core::kubernetes::models::UserProfileInfo {
                active_context: Some("prod-ctx".to_string()),
                cluster_name: Some("Prod".to_string()),
                server_url: None,
                user_name: None,
                auth_type: "token".to_string(),
                kubeconfig_paths: vec![],
                k8s_version: Some("v1.31.2".to_string()),
            },
            reused_connection: false,
            evicted_cluster_id: None,
        },
    );
    assert!(connect_cmds.iter().any(|c| matches!(
        c,
        ClusterBridgeCommand::LoadPods { cluster_id, generation: 1 } if cluster_id == "prod-ctx"
    )));
}

#[test]
fn test_pods_loaded_and_failed_events_update_state() {
    let mut state = ClusterSwitcherState::new();
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();

    resources.pods.begin_load_for_cluster("prod-ctx");
    let gen1 = resources.pods.generation;

    apply_cluster_event_with_workspace(
        &mut state,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::PodsLoaded {
            cluster_id: "prod-ctx".to_string(),
            generation: gen1,
            pods: vec![make_test_pod("api-0", "prod")],
        },
    );
    assert_eq!(resources.pods.status, crate::state::PodsLoadStatus::Loaded);
    assert_eq!(resources.pods.pods.len(), 1);

    resources.pods.begin_refresh();
    let gen2 = resources.pods.generation;
    apply_cluster_event_with_workspace(
        &mut state,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::PodsLoadFailed {
            cluster_id: "prod-ctx".to_string(),
            generation: gen2,
            message: "forbidden".to_string(),
        },
    );
    assert_eq!(resources.pods.status, crate::state::PodsLoadStatus::Error);
    assert_eq!(resources.pods.error_message.as_deref(), Some("forbidden"));

    apply_cluster_event_with_workspace(
        &mut state,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ClusterUnreachable {
            generation: 0,
            outcome: orbit_core::kubernetes::manager::ClusterSwitchOutcome {
                context_name: "prod-ctx".to_string(),
                healthy: false,
                k8s_version: None,
                error_message: Some("timeout".to_string()),
            },
            clusters: vec![],
            profile: orbit_core::kubernetes::models::UserProfileInfo {
                active_context: Some("prod-ctx".to_string()),
                cluster_name: Some("Prod".to_string()),
                server_url: None,
                user_name: None,
                auth_type: "token".to_string(),
                kubeconfig_paths: vec![],
                k8s_version: None,
            },
        },
    );
    assert!(resources.pods.cluster_id.is_none());
    assert!(resources.pods.pods.is_empty());
    assert_eq!(resources.pods.status, crate::state::PodsLoadStatus::Idle);
}

#[test]
fn test_build_pod_context_menu_entries_contains_expected_actions() {
    let pod = make_test_pod("api-0", "prod");
    let entries = views::pods::build_pod_context_menu_entries(
        &pod,
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
    );
    let items: Vec<&crate::components::ContextMenuItem> = entries
        .iter()
        .filter_map(|e| match e {
            ContextMenuEntry::Item(item) => Some(item),
            ContextMenuEntry::Separator => None,
        })
        .collect();
    let ids: Vec<&str> = items.iter().map(|i| i.id.as_ref()).collect();
    assert_eq!(
        ids,
        vec![
            "copy-name",
            "copy-image",
            "filter-namespace",
            "refresh",
            "view-details",
            "view-yaml",
            "edit",
            "clone",
            "view-logs",
            "exec-shell",
            "port-forward",
            "restart-pod",
            "delete-pod",
        ]
    );
    let copy_image_item = items.iter().find(|i| i.id == "copy-image").unwrap();
    assert!(!copy_image_item.disabled);
    assert!(copy_image_item.on_select.is_some());

    let delete_item = items.iter().find(|i| i.id == "delete-pod").unwrap();
    assert!(!delete_item.disabled);
    assert!(delete_item.danger);

    let mut pod_no_images = pod;
    pod_no_images.images.clear();
    let disabled_entries = views::pods::build_pod_context_menu_entries(
        &pod_no_images,
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
    );
    assert!(matches!(
        &disabled_entries[1],
        ContextMenuEntry::Item(item)
            if item.id.as_ref() == "copy-image" && item.disabled && item.on_select.is_none()
    ));
}

fn make_test_service(name: &str, namespace: &str) -> orbit_core::kubernetes::models::ServiceInfo {
    orbit_core::kubernetes::models::ServiceInfo {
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
        uid: format!("uid-{name}"),
        selector: Default::default(),
        labels: Default::default(),
        ports_list: Vec::new(),
        endpoints_list: Vec::new(),
        events: Vec::new(),
    }
}

#[test]
fn test_selecting_services_view_triggers_load_services_command() {
    let mut state = ClusterSwitcherState::new();
    state.connection_state = ClusterConnectionState::Connected {
        cluster_id: "prod-ctx".to_string(),
        display_name: "Prod".to_string(),
        k8s_version: Some("v1.31.2".to_string()),
    };
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();
    let mut tabs = WorkspaceTabsState::default();
    tabs.activate_cluster("prod-ctx");

    let cmds = select_workspace_view_with_tabs(
        &state,
        &mut sidebar,
        &mut resources,
        &mut tabs,
        WorkspaceView::Services,
    );
    assert_eq!(tabs.active_view(), Some(WorkspaceView::Services));
    assert_eq!(sidebar.active_view, WorkspaceView::Services);
    assert!(cmds.iter().any(|c| matches!(
        c,
        ClusterBridgeCommand::LoadServices { cluster_id, generation: 1 } if cluster_id == "prod-ctx"
    )));

    // Connecting while already on WorkspaceView::Services also dispatches LoadServices.
    let mut resources_on_connect = WorkspaceResourcesState::default();
    let connect_cmds = apply_cluster_event_with_workspace(
        &mut state,
        &mut sidebar,
        &mut resources_on_connect,
        ClusterBridgeEvent::ClusterConnected {
            generation: 0,
            outcome: orbit_core::kubernetes::manager::ClusterSwitchOutcome {
                context_name: "prod-ctx".to_string(),
                healthy: true,
                k8s_version: Some("v1.31.2".to_string()),
                error_message: None,
            },
            clusters: vec![],
            profile: orbit_core::kubernetes::models::UserProfileInfo {
                active_context: Some("prod-ctx".to_string()),
                cluster_name: Some("Prod".to_string()),
                server_url: None,
                user_name: None,
                auth_type: "token".to_string(),
                kubeconfig_paths: vec![],
                k8s_version: Some("v1.31.2".to_string()),
            },
            reused_connection: false,
            evicted_cluster_id: None,
        },
    );
    assert!(connect_cmds.iter().any(|c| matches!(
        c,
        ClusterBridgeCommand::LoadServices { cluster_id, generation: 1 } if cluster_id == "prod-ctx"
    )));
}

#[test]
fn test_services_loaded_and_failed_events_update_state() {
    let mut state = ClusterSwitcherState::new();
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();

    resources.services.begin_load_for_cluster("prod-ctx");
    let gen1 = resources.services.generation;

    // Stale generation should be ignored
    apply_cluster_event_with_workspace(
        &mut state,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ServicesLoaded {
            cluster_id: "prod-ctx".to_string(),
            generation: gen1 + 99,
            services: vec![make_test_service("stale-svc", "prod")],
        },
    );
    assert!(resources.services.services.is_empty());

    // Matching generation updates state
    apply_cluster_event_with_workspace(
        &mut state,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ServicesLoaded {
            cluster_id: "prod-ctx".to_string(),
            generation: gen1,
            services: vec![make_test_service("api-svc", "prod")],
        },
    );
    assert_eq!(
        resources.services.status,
        crate::state::ServicesLoadStatus::Loaded
    );
    assert_eq!(resources.services.services.len(), 1);

    resources.services.begin_refresh();
    let gen2 = resources.services.generation;
    apply_cluster_event_with_workspace(
        &mut state,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ServicesLoadFailed {
            cluster_id: "prod-ctx".to_string(),
            generation: gen2,
            message: "forbidden".to_string(),
        },
    );
    assert_eq!(
        resources.services.status,
        crate::state::ServicesLoadStatus::Error
    );
    assert_eq!(
        resources.services.error_message.as_deref(),
        Some("forbidden")
    );
}

#[test]
fn test_apply_cluster_event_resets_services_on_connect_and_disconnect() {
    let mut state = ClusterSwitcherState::new();
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();

    resources.services.begin_load_for_cluster("old-ctx");
    let gen1 = resources.services.generation;
    resources.services.apply_loaded(
        "old-ctx",
        gen1,
        vec![make_test_service("old-svc", "default")],
    );
    assert_eq!(resources.services.services.len(), 1);

    // Connecting to a new cluster while on another view resets services for that cluster
    sidebar.active_view = WorkspaceView::Overview;
    apply_cluster_event_with_workspace(
        &mut state,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ClusterConnected {
            generation: 0,
            outcome: orbit_core::kubernetes::manager::ClusterSwitchOutcome {
                context_name: "prod-ctx".to_string(),
                healthy: true,
                k8s_version: Some("v1.31.2".to_string()),
                error_message: None,
            },
            clusters: vec![],
            profile: orbit_core::kubernetes::models::UserProfileInfo {
                active_context: Some("prod-ctx".to_string()),
                cluster_name: Some("Prod".to_string()),
                server_url: None,
                user_name: None,
                auth_type: "token".to_string(),
                kubeconfig_paths: vec![],
                k8s_version: Some("v1.31.2".to_string()),
            },
            reused_connection: false,
            evicted_cluster_id: None,
        },
    );
    assert_eq!(resources.services.cluster_id.as_deref(), Some("prod-ctx"));
    assert_eq!(
        resources.services.status,
        crate::state::ServicesLoadStatus::Idle
    );
    assert!(resources.services.services.is_empty());

    // Disconnecting clears cluster_id and services
    apply_cluster_event_with_workspace(
        &mut state,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ClusterUnreachable {
            generation: 0,
            outcome: orbit_core::kubernetes::manager::ClusterSwitchOutcome {
                context_name: "prod-ctx".to_string(),
                healthy: false,
                k8s_version: None,
                error_message: Some("timeout".to_string()),
            },
            clusters: vec![],
            profile: orbit_core::kubernetes::models::UserProfileInfo {
                active_context: Some("prod-ctx".to_string()),
                cluster_name: Some("Prod".to_string()),
                server_url: None,
                user_name: None,
                auth_type: "token".to_string(),
                kubeconfig_paths: vec![],
                k8s_version: None,
            },
        },
    );
    assert!(resources.services.cluster_id.is_none());
    assert!(resources.services.services.is_empty());
    assert_eq!(
        resources.services.status,
        crate::state::ServicesLoadStatus::Idle
    );
}

#[test]
fn test_service_drawer_and_context_menu_wiring() {
    let mut drawer = ResourceDrawerState::default();
    let target = ResourceDrawerTarget::Service {
        name: "api-svc".to_string(),
        namespace: "prod".to_string(),
    };
    let yaml_cmd =
        drawer.open_or_switch(Some("prod-ctx"), target.clone(), ResourceDrawerTabId::Yaml);
    assert!(yaml_cmd.is_some());
    assert!(drawer.is_open);
    assert_eq!(drawer.target, Some(target));

    let svc = make_test_service("api-svc", "prod");
    let entries = views::services::build_service_context_menu_entries(
        &svc,
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
    );
    let items: Vec<&crate::components::ContextMenuItem> = entries
        .iter()
        .filter_map(|e| match e {
            ContextMenuEntry::Item(item) => Some(item),
            ContextMenuEntry::Separator => None,
        })
        .collect();
    let delete_item = items.iter().find(|i| i.id == "delete-service").unwrap();
    assert!(!delete_item.disabled);
    assert!(delete_item.danger);
}

fn make_test_configmap(
    name: &str,
    namespace: &str,
) -> orbit_core::kubernetes::models::ConfigMapInfo {
    orbit_core::kubernetes::models::ConfigMapInfo {
        name: name.to_string(),
        namespace: namespace.to_string(),
        labels: Default::default(),
        annotations: 0,
        created: String::new(),
        age: "1h".to_string(),
        resource_version: "1".to_string(),
        immutable: false,
        keys_count: 1,
        size: "32 B".to_string(),
        mounted_pods: 1,
        used_by: Vec::new(),
        data: Default::default(),
    }
}

#[test]
fn test_selecting_configmaps_view_triggers_load_configmaps_command() {
    let mut switcher = ClusterSwitcherState::new();
    switcher.connection_state = ClusterConnectionState::Connected {
        cluster_id: "prod-ctx".to_string(),
        display_name: "prod".to_string(),
        k8s_version: None,
    };
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();

    let cmd = select_workspace_view_with_state(
        &switcher,
        &mut sidebar,
        &mut resources,
        WorkspaceView::ConfigMaps,
    );
    assert_eq!(
        cmd,
        Some(ClusterBridgeCommand::LoadConfigMaps {
            cluster_id: "prod-ctx".to_string(),
            generation: 1,
        })
    );
    assert_eq!(sidebar.active_view, WorkspaceView::ConfigMaps);
    assert_eq!(
        resources.configmaps.status,
        crate::state::ConfigMapsLoadStatus::Loading
    );
}

#[test]
fn test_configmaps_loaded_and_failed_events_update_state() {
    let mut switcher = ClusterSwitcherState::new();
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();

    let _ = resources.configmaps.begin_load_for_cluster("prod-ctx");
    let cm = make_test_configmap("app-config", "prod");

    // Stale generation is ignored
    apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ConfigMapsLoaded {
            cluster_id: "prod-ctx".to_string(),
            generation: 99,
            configmaps: vec![cm.clone()],
        },
    );
    assert!(resources.configmaps.configmaps.is_empty());

    // Matching generation updates state
    apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ConfigMapsLoaded {
            cluster_id: "prod-ctx".to_string(),
            generation: 1,
            configmaps: vec![cm],
        },
    );
    assert_eq!(resources.configmaps.configmaps.len(), 1);
    assert_eq!(
        resources.configmaps.status,
        crate::state::ConfigMapsLoadStatus::Loaded
    );

    let _ = resources.configmaps.begin_refresh();
    apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ConfigMapsLoadFailed {
            cluster_id: "prod-ctx".to_string(),
            generation: 2,
            message: "forbidden".to_string(),
        },
    );
    assert_eq!(
        resources.configmaps.status,
        crate::state::ConfigMapsLoadStatus::Error
    );
    assert_eq!(
        resources.configmaps.error_message.as_deref(),
        Some("forbidden")
    );
}

#[test]
fn test_apply_cluster_event_resets_configmaps_on_connect_and_disconnect() {
    use orbit_core::kubernetes::manager::ClusterSwitchOutcome;
    use orbit_core::kubernetes::models::UserProfileInfo;

    let mut switcher = ClusterSwitcherState::new();
    let mut sidebar = SidebarLayoutState::new();
    sidebar.select_view(WorkspaceView::ConfigMaps);
    let mut resources = WorkspaceResourcesState::default();

    let connect_event = ClusterBridgeEvent::ClusterConnected {
        generation: 0,
        outcome: ClusterSwitchOutcome {
            context_name: "prod-ctx".to_string(),
            healthy: true,
            k8s_version: Some("v1.31.1".to_string()),
            error_message: None,
        },
        clusters: vec![],
        profile: UserProfileInfo {
            active_context: Some("prod-ctx".to_string()),
            user_name: None,
            auth_type: "None".to_string(),
            cluster_name: Some("prod".to_string()),
            server_url: Some("https://10.0.0.10:6443".to_string()),
            kubeconfig_paths: vec![],
            k8s_version: Some("v1.31.1".to_string()),
        },
        reused_connection: false,
        evicted_cluster_id: None,
    };

    let cmds = apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        connect_event,
    );
    assert!(cmds.contains(&ClusterBridgeCommand::LoadConfigMaps {
        cluster_id: "prod-ctx".to_string(),
        generation: 1,
    }));

    apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ClusterUnreachable {
            generation: 0,
            outcome: ClusterSwitchOutcome {
                context_name: "prod-ctx".to_string(),
                healthy: false,
                k8s_version: None,
                error_message: Some("timeout".to_string()),
            },
            clusters: vec![],
            profile: UserProfileInfo {
                active_context: Some("prod-ctx".to_string()),
                user_name: None,
                auth_type: "None".to_string(),
                cluster_name: None,
                server_url: None,
                kubeconfig_paths: vec![],
                k8s_version: None,
            },
        },
    );
    assert_eq!(
        resources.configmaps.status,
        crate::state::ConfigMapsLoadStatus::Idle
    );
    assert!(resources.configmaps.cluster_id.is_none());
    assert!(resources.configmaps.configmaps.is_empty());
}

#[test]
fn test_configmap_drawer_target_and_context_menu_integration() {
    let mut drawer = ResourceDrawerState::default();
    let target = ResourceDrawerTarget::ConfigMap {
        name: "app-config".to_string(),
        namespace: "prod".to_string(),
    };
    let yaml_cmd =
        drawer.open_or_switch(Some("prod-ctx"), target.clone(), ResourceDrawerTabId::Yaml);
    assert!(yaml_cmd.is_some());
    assert!(drawer.is_open);
    assert_eq!(drawer.target, Some(target));
    let _ = drawer.select_tab(
        Some("prod-ctx"),
        ResourceDrawerTabId::Custom(SharedString::from("data")),
    );
    assert_eq!(
        drawer.active_tab,
        ResourceDrawerTabId::Custom(SharedString::from("data"))
    );

    let cm = make_test_configmap("app-config", "prod");
    let entries = views::configmaps::build_configmap_context_menu_entries(
        &cm,
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
    );
    let items: Vec<&crate::components::ContextMenuItem> = entries
        .iter()
        .filter_map(|e| match e {
            ContextMenuEntry::Item(item) => Some(item),
            ContextMenuEntry::Separator => None,
        })
        .collect();
    let delete_item = items.iter().find(|i| i.id == "delete-configmap").unwrap();
    assert!(!delete_item.disabled);
    assert!(delete_item.danger);
}

fn make_test_secret(name: &str, namespace: &str) -> orbit_core::kubernetes::models::SecretInfo {
    let mut data = std::collections::BTreeMap::new();
    data.insert("password".to_string(), "c2VjcmV0".to_string());
    orbit_core::kubernetes::models::SecretInfo {
        name: name.to_string(),
        namespace: namespace.to_string(),
        labels: Default::default(),
        annotations: 0,
        created: String::new(),
        age: "1h".to_string(),
        resource_version: "1".to_string(),
        r#type: "Opaque".to_string(),
        immutable: false,
        keys_count: 1,
        size: "14 B".to_string(),
        mounted_pods: 1,
        used_by: Vec::new(),
        data,
    }
}

#[test]
fn test_selecting_secrets_view_triggers_load_secrets_command() {
    let mut switcher = ClusterSwitcherState::new();
    switcher.connection_state = ClusterConnectionState::Connected {
        cluster_id: "prod-ctx".to_string(),
        display_name: "prod".to_string(),
        k8s_version: None,
    };
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();

    let cmd = select_workspace_view_with_state(
        &switcher,
        &mut sidebar,
        &mut resources,
        WorkspaceView::Secrets,
    );
    assert_eq!(
        cmd,
        Some(ClusterBridgeCommand::LoadSecrets {
            cluster_id: "prod-ctx".to_string(),
            generation: 1,
        })
    );
    assert_eq!(sidebar.active_view, WorkspaceView::Secrets);
    assert_eq!(
        resources.secrets.status,
        crate::state::SecretsLoadStatus::Loading
    );
}

#[test]
fn test_secrets_loaded_and_failed_events_update_state() {
    let mut switcher = ClusterSwitcherState::new();
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();

    let _ = resources.secrets.begin_load_for_cluster("prod-ctx");
    let sec = make_test_secret("db-creds", "prod");

    // Stale generation is ignored
    apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::SecretsLoaded {
            cluster_id: "prod-ctx".to_string(),
            generation: 99,
            secrets: vec![sec.clone()],
        },
    );
    assert!(resources.secrets.secrets.is_empty());

    // Matching generation updates state
    apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::SecretsLoaded {
            cluster_id: "prod-ctx".to_string(),
            generation: 1,
            secrets: vec![sec],
        },
    );
    assert_eq!(resources.secrets.secrets.len(), 1);
    assert_eq!(
        resources.secrets.status,
        crate::state::SecretsLoadStatus::Loaded
    );

    let _ = resources.secrets.begin_refresh();
    apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::SecretsLoadFailed {
            cluster_id: "prod-ctx".to_string(),
            generation: 2,
            message: "forbidden".to_string(),
        },
    );
    assert_eq!(
        resources.secrets.status,
        crate::state::SecretsLoadStatus::Error
    );
    assert_eq!(
        resources.secrets.error_message.as_deref(),
        Some("forbidden")
    );
}

#[test]
fn test_apply_cluster_event_resets_secrets_on_connect_and_disconnect() {
    use orbit_core::kubernetes::manager::ClusterSwitchOutcome;
    use orbit_core::kubernetes::models::UserProfileInfo;

    let mut switcher = ClusterSwitcherState::new();
    let mut sidebar = SidebarLayoutState::new();
    sidebar.select_view(WorkspaceView::Secrets);
    let mut resources = WorkspaceResourcesState::default();

    let connect_event = ClusterBridgeEvent::ClusterConnected {
        generation: 0,
        outcome: ClusterSwitchOutcome {
            context_name: "prod-ctx".to_string(),
            healthy: true,
            k8s_version: Some("v1.31.1".to_string()),
            error_message: None,
        },
        clusters: vec![],
        profile: UserProfileInfo {
            active_context: Some("prod-ctx".to_string()),
            user_name: None,
            auth_type: "None".to_string(),
            cluster_name: Some("prod".to_string()),
            server_url: Some("https://10.0.0.10:6443".to_string()),
            kubeconfig_paths: vec![],
            k8s_version: Some("v1.31.1".to_string()),
        },
        reused_connection: false,
        evicted_cluster_id: None,
    };

    let cmds = apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        connect_event,
    );
    assert!(cmds.contains(&ClusterBridgeCommand::LoadSecrets {
        cluster_id: "prod-ctx".to_string(),
        generation: 1,
    }));

    apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ClusterUnreachable {
            generation: 0,
            outcome: ClusterSwitchOutcome {
                context_name: "prod-ctx".to_string(),
                healthy: false,
                k8s_version: None,
                error_message: Some("timeout".to_string()),
            },
            clusters: vec![],
            profile: UserProfileInfo {
                active_context: Some("prod-ctx".to_string()),
                user_name: None,
                auth_type: "None".to_string(),
                cluster_name: None,
                server_url: None,
                kubeconfig_paths: vec![],
                k8s_version: None,
            },
        },
    );
    assert_eq!(
        resources.secrets.status,
        crate::state::SecretsLoadStatus::Idle
    );
    assert!(resources.secrets.cluster_id.is_none());
    assert!(resources.secrets.secrets.is_empty());
}

#[test]
fn test_secret_drawer_target_reveal_toggle_and_context_menu_integration() {
    let mut drawer = ResourceDrawerState::default();
    let target = ResourceDrawerTarget::Secret {
        name: "db-creds".to_string(),
        namespace: "prod".to_string(),
    };
    let yaml_cmd =
        drawer.open_or_switch(Some("prod-ctx"), target.clone(), ResourceDrawerTabId::Yaml);
    assert!(yaml_cmd.is_some());
    assert!(drawer.is_open);
    assert_eq!(drawer.target, Some(target));

    let _ = drawer.select_tab(
        Some("prod-ctx"),
        ResourceDrawerTabId::Custom(SharedString::from("data")),
    );
    assert_eq!(
        drawer.active_tab,
        ResourceDrawerTabId::Custom(SharedString::from("data"))
    );

    assert!(!drawer.is_secret_key_revealed("password"));
    drawer.toggle_secret_key_revealed("password");
    assert!(drawer.is_secret_key_revealed("password"));
    drawer.close();
    assert!(!drawer.is_secret_key_revealed("password"));

    let sec = make_test_secret("db-creds", "prod");
    let entries = views::secrets::build_secret_context_menu_entries(
        &sec,
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
        |_, _| {},
    );
    let items: Vec<&crate::components::ContextMenuItem> = entries
        .iter()
        .filter_map(|e| match e {
            ContextMenuEntry::Item(item) => Some(item),
            ContextMenuEntry::Separator => None,
        })
        .collect();
    let delete_item = items.iter().find(|i| i.id == "delete-secret").unwrap();
    assert!(!delete_item.disabled);
    assert!(delete_item.danger);
}

#[test]
fn test_settings_persisted_config_restores_theme_and_experience_on_launch() {
    let _guard = orbit_core::config::TestConfigDirGuard::new("gpui_settings_relaunch");
    let mut config = OrbitConfig::default();
    config.update_theme_mode("system");
    config.update_ui_style("paper");
    config.update_accent_color("emerald");
    config.update_enable_experience_features(true);
    config.save().expect("save should succeed");

    let reloaded = OrbitConfig::load();
    let restored = OrbitTheme::from_config(&reloaded, WindowAppearance::Light);

    assert_eq!(restored.preset, crate::theme::ThemePreset::Light);
    assert_eq!(restored.mode, ThemeMode::Light);
    assert!(!restored.is_dark);
    assert_eq!(restored.style.ui_style, UiStyle::Flat);
    assert_eq!(restored.accent_id, AccentColor::Blue);
    assert_eq!(reloaded.ui_style(), "paper");
    assert_eq!(reloaded.accent_color(), "emerald");
    assert!(reloaded.enable_experience_features());
}

fn make_test_statefulset(
    name: &str,
    namespace: &str,
) -> orbit_core::kubernetes::models::StatefulSetInfo {
    orbit_core::kubernetes::models::StatefulSetInfo {
        kind: "StatefulSet".to_string(),
        name: name.to_string(),
        namespace: namespace.to_string(),
        status: "Running".to_string(),
        replicas: orbit_core::kubernetes::models::Replicas {
            current: 3,
            desired: 3,
        },
        age: "1d".to_string(),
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
fn test_selecting_statefulsets_view_triggers_load_when_connected() {
    let mut switcher = ClusterSwitcherState::new();
    switcher.connection_state = ClusterConnectionState::Connected {
        cluster_id: "prod-ctx".to_string(),
        display_name: "prod".to_string(),
        k8s_version: Some("v1.30.0".to_string()),
    };
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();

    let cmd = select_workspace_view_with_state(
        &switcher,
        &mut sidebar,
        &mut resources,
        WorkspaceView::StatefulSets,
    );

    assert_eq!(sidebar.active_view, WorkspaceView::StatefulSets);
    assert_eq!(
        cmd,
        Some(ClusterBridgeCommand::LoadStatefulSets {
            cluster_id: "prod-ctx".to_string(),
            generation: 1,
        })
    );
}

#[test]
fn test_statefulsets_loaded_and_failed_events_update_state() {
    let mut switcher = ClusterSwitcherState::new();
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();

    let _ = resources.statefulsets.begin_load_for_cluster("prod-ctx");
    let ss = make_test_statefulset("redis", "cache");

    apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::StatefulSetsLoaded {
            cluster_id: "prod-ctx".to_string(),
            generation: 1,
            statefulsets: vec![ss],
        },
    );
    assert_eq!(resources.statefulsets.statefulsets.len(), 1);
    assert_eq!(
        resources.statefulsets.status,
        crate::state::StatefulSetsLoadStatus::Loaded
    );

    let _ = resources.statefulsets.begin_refresh();
    apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::StatefulSetsLoadFailed {
            cluster_id: "prod-ctx".to_string(),
            generation: 2,
            message: "forbidden".to_string(),
        },
    );
    assert_eq!(
        resources.statefulsets.status,
        crate::state::StatefulSetsLoadStatus::Error
    );
    assert_eq!(
        resources.statefulsets.error_message.as_deref(),
        Some("forbidden")
    );
}

#[test]
fn test_connecting_while_on_statefulsets_view_dispatches_load_statefulsets() {
    use orbit_core::kubernetes::manager::ClusterSwitchOutcome;
    use orbit_core::kubernetes::models::UserProfileInfo;

    let mut switcher = ClusterSwitcherState::new();
    let mut sidebar = SidebarLayoutState::new();
    sidebar.select_view(WorkspaceView::StatefulSets);
    let mut resources = WorkspaceResourcesState::default();

    let cmds = apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ClusterConnected {
            generation: 0,
            outcome: ClusterSwitchOutcome {
                context_name: "prod-ctx".to_string(),
                healthy: true,
                k8s_version: Some("v1.30.0".to_string()),
                error_message: None,
            },
            clusters: Vec::new(),
            profile: UserProfileInfo {
                active_context: Some("prod-ctx".to_string()),
                user_name: None,
                auth_type: "None".to_string(),
                cluster_name: Some("prod".to_string()),
                server_url: Some("https://10.0.0.10:6443".to_string()),
                kubeconfig_paths: vec![],
                k8s_version: Some("v1.30.0".to_string()),
            },
            reused_connection: false,
            evicted_cluster_id: None,
        },
    );

    assert!(cmds.iter().any(|c| matches!(
        c,
        ClusterBridgeCommand::LoadStatefulSets { cluster_id, .. } if cluster_id == "prod-ctx"
    )));
}

#[test]
fn test_selecting_workloads_overview_dispatches_load_and_applies_snapshot_lifecycle() {
    use crate::state::WorkloadsOverviewLoadStatus;
    use orbit_core::kubernetes::manager::ClusterSwitchOutcome;
    use orbit_core::kubernetes::models::UserProfileInfo;
    use orbit_core::kubernetes::workloads_overview::{
        WorkloadHealthItem, WorkloadHealthStatus, WorkloadKindSnapshot, WorkloadsOverviewSnapshot,
    };

    let mut switcher = ClusterSwitcherState::new();
    switcher.connection_state = ClusterConnectionState::Connected {
        cluster_id: "prod-ctx".to_string(),
        display_name: "prod".to_string(),
        k8s_version: Some("v1.31.0".to_string()),
    };
    switcher.active_cluster_id = Some("prod-ctx".to_string());

    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();

    // Selecting WorkloadsOverview while connected dispatches LoadWorkloadsOverview
    let cmd = select_workspace_view_with_state(
        &switcher,
        &mut sidebar,
        &mut resources,
        WorkspaceView::WorkloadsOverview,
    );
    assert_eq!(
        cmd,
        Some(ClusterBridgeCommand::LoadWorkloadsOverview {
            cluster_id: "prod-ctx".to_string(),
            generation: 1,
        })
    );
    assert_eq!(
        resources.workloads_overview.status,
        WorkloadsOverviewLoadStatus::Loading
    );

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

    // Stale generation is ignored
    apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::WorkloadsOverviewLoaded {
            cluster_id: "prod-ctx".to_string(),
            generation: 99,
            snapshot: sample.clone(),
        },
    );
    assert!(resources.workloads_overview.snapshot.is_none());

    // Matching generation applies snapshot
    apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::WorkloadsOverviewLoaded {
            cluster_id: "prod-ctx".to_string(),
            generation: 1,
            snapshot: sample.clone(),
        },
    );
    assert_eq!(
        resources.workloads_overview.status,
        WorkloadsOverviewLoadStatus::Loaded
    );
    assert_eq!(
        resources.workloads_overview.snapshot.as_ref(),
        Some(&sample)
    );

    // Disconnect resets workloads_overview
    apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ConnectionError {
            generation: 0,
            cluster_id: Some("prod-ctx".to_string()),
            message: "offline".to_string(),
            clusters: Vec::new(),
        },
    );
    assert_eq!(
        resources.workloads_overview.status,
        WorkloadsOverviewLoadStatus::Idle
    );
    assert!(resources.workloads_overview.snapshot.is_none());

    // Reconnecting while WorkloadsOverview is active triggers LoadWorkloadsOverview
    sidebar.active_view = WorkspaceView::WorkloadsOverview;
    let reconnect_cmds = apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ClusterConnected {
            generation: 0,
            outcome: ClusterSwitchOutcome {
                context_name: "prod-ctx".to_string(),
                healthy: true,
                k8s_version: Some("v1.31.0".to_string()),
                error_message: None,
            },
            clusters: Vec::new(),
            profile: UserProfileInfo {
                active_context: Some("prod-ctx".to_string()),
                user_name: None,
                auth_type: "None".to_string(),
                cluster_name: Some("prod".to_string()),
                server_url: Some("https://10.0.0.10:6443".to_string()),
                kubeconfig_paths: vec![],
                k8s_version: Some("v1.31.0".to_string()),
            },
            reused_connection: false,
            evicted_cluster_id: None,
        },
    );
    assert!(reconnect_cmds.iter().any(|c| matches!(
        c,
        ClusterBridgeCommand::LoadWorkloadsOverview { cluster_id, .. } if cluster_id == "prod-ctx"
    )));
}

#[test]
fn test_workloads_overview_card_navigation_opens_target_view_and_loads_implemented_workloads() {
    let mut switcher = ClusterSwitcherState::new();
    switcher.connection_state = ClusterConnectionState::Connected {
        cluster_id: "prod-ctx".to_string(),
        display_name: "prod".to_string(),
        k8s_version: Some("v1.31.0".to_string()),
    };
    switcher.active_cluster_id = Some("prod-ctx".to_string());

    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();
    let mut tabs = WorkspaceTabsState::default();
    tabs.activate_cluster("prod-ctx");

    // Start on WorkloadsOverview
    let _ = select_workspace_view_with_tabs(
        &switcher,
        &mut sidebar,
        &mut resources,
        &mut tabs,
        WorkspaceView::WorkloadsOverview,
    );
    assert_eq!(sidebar.active_view, WorkspaceView::WorkloadsOverview);

    // Navigate to Pods
    let pods_cmds = select_workspace_view_with_tabs(
        &switcher,
        &mut sidebar,
        &mut resources,
        &mut tabs,
        WorkspaceView::Pods,
    );
    assert_eq!(sidebar.active_view, WorkspaceView::Pods);
    assert_eq!(tabs.active_view(), Some(WorkspaceView::Pods));
    assert!(pods_cmds.iter().any(|c| matches!(
        c,
        ClusterBridgeCommand::LoadPods { cluster_id, .. } if cluster_id == "prod-ctx"
    )));

    // Navigate to Deployments
    let dep_cmds = select_workspace_view_with_tabs(
        &switcher,
        &mut sidebar,
        &mut resources,
        &mut tabs,
        WorkspaceView::Deployments,
    );
    assert_eq!(sidebar.active_view, WorkspaceView::Deployments);
    assert_eq!(tabs.active_view(), Some(WorkspaceView::Deployments));
    assert!(dep_cmds.iter().any(|c| matches!(
        c,
        ClusterBridgeCommand::LoadDeployments { cluster_id, .. } if cluster_id == "prod-ctx"
    )));

    // Navigate to StatefulSets
    let sts_cmds = select_workspace_view_with_tabs(
        &switcher,
        &mut sidebar,
        &mut resources,
        &mut tabs,
        WorkspaceView::StatefulSets,
    );
    assert_eq!(sidebar.active_view, WorkspaceView::StatefulSets);
    assert_eq!(tabs.active_view(), Some(WorkspaceView::StatefulSets));
    assert!(sts_cmds.iter().any(|c| matches!(
        c,
        ClusterBridgeCommand::LoadStatefulSets { cluster_id, .. } if cluster_id == "prod-ctx"
    )));

    // Navigate to DaemonSets
    let ds_cmds = select_workspace_view_with_tabs(
        &switcher,
        &mut sidebar,
        &mut resources,
        &mut tabs,
        WorkspaceView::DaemonSets,
    );
    assert_eq!(sidebar.active_view, WorkspaceView::DaemonSets);
    assert_eq!(tabs.active_view(), Some(WorkspaceView::DaemonSets));
    assert!(ds_cmds.iter().any(|c| matches!(
        c,
        ClusterBridgeCommand::LoadDaemonSets { cluster_id, .. } if cluster_id == "prod-ctx"
    )));

    // Navigate to Jobs
    let jobs_cmds = select_workspace_view_with_tabs(
        &switcher,
        &mut sidebar,
        &mut resources,
        &mut tabs,
        WorkspaceView::Jobs,
    );
    assert_eq!(sidebar.active_view, WorkspaceView::Jobs);
    assert_eq!(tabs.active_view(), Some(WorkspaceView::Jobs));
    assert!(jobs_cmds.iter().any(|c| matches!(
        c,
        ClusterBridgeCommand::LoadJobs { cluster_id, .. } if cluster_id == "prod-ctx"
    )));

    // Navigate to ReplicaSets
    let rs_cmds = select_workspace_view_with_tabs(
        &switcher,
        &mut sidebar,
        &mut resources,
        &mut tabs,
        WorkspaceView::ReplicaSets,
    );
    assert_eq!(sidebar.active_view, WorkspaceView::ReplicaSets);
    assert_eq!(tabs.active_view(), Some(WorkspaceView::ReplicaSets));
    assert!(rs_cmds.iter().any(|c| matches!(
        c,
        ClusterBridgeCommand::LoadReplicaSets { cluster_id, .. } if cluster_id == "prod-ctx"
    )));
}

fn make_test_replicaset(
    name: &str,
    namespace: &str,
) -> orbit_core::kubernetes::models::ReplicaSetInfo {
    orbit_core::kubernetes::models::ReplicaSetInfo {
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
fn test_replicasets_loaded_and_failed_events_and_loading_flag() {
    let mut switcher = ClusterSwitcherState::new();
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();

    assert!(is_workspace_view_loading(
        WorkspaceView::ReplicaSets,
        WorkspaceLoadingFlags {
            replicasets: true,
            ..Default::default()
        },
    ));
    assert!(!is_workspace_view_loading(
        WorkspaceView::ReplicaSets,
        WorkspaceLoadingFlags {
            deployments: true,
            ..Default::default()
        },
    ));

    let _ = resources.replicasets.begin_load_for_cluster("prod-ctx");
    let rs = make_test_replicaset("web-7f8b", "prod");

    apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ReplicaSetsLoaded {
            cluster_id: "prod-ctx".to_string(),
            generation: 1,
            replicasets: vec![rs],
        },
    );
    assert_eq!(resources.replicasets.replicasets.len(), 1);
    assert_eq!(
        resources.replicasets.status,
        crate::state::ReplicaSetsLoadStatus::Loaded
    );

    let _ = resources.replicasets.begin_refresh();
    apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ReplicaSetsLoadFailed {
            cluster_id: "prod-ctx".to_string(),
            generation: 2,
            message: "forbidden".to_string(),
        },
    );
    assert_eq!(
        resources.replicasets.status,
        crate::state::ReplicaSetsLoadStatus::Error
    );
    assert_eq!(
        resources.replicasets.error_message.as_deref(),
        Some("forbidden")
    );
}

fn make_test_daemonset(
    name: &str,
    namespace: &str,
) -> orbit_core::kubernetes::models::DaemonSetInfo {
    orbit_core::kubernetes::models::DaemonSetInfo {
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
        age: "1d".to_string(),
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
fn test_selecting_daemonsets_view_dispatches_load_and_applies_events() {
    let mut switcher = ClusterSwitcherState::new();
    switcher.connection_state = ClusterConnectionState::Connected {
        cluster_id: "prod-ctx".to_string(),
        display_name: "prod".to_string(),
        k8s_version: Some("v1.31.0".to_string()),
    };
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();

    let cmd = select_workspace_view_with_state(
        &switcher,
        &mut sidebar,
        &mut resources,
        WorkspaceView::DaemonSets,
    );
    assert_eq!(sidebar.active_view, WorkspaceView::DaemonSets);
    assert_eq!(
        cmd,
        Some(ClusterBridgeCommand::LoadDaemonSets {
            cluster_id: "prod-ctx".to_string(),
            generation: 1,
        })
    );

    let ds = make_test_daemonset("fluent-bit", "logging");
    apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::DaemonSetsLoaded {
            cluster_id: "prod-ctx".to_string(),
            generation: 1,
            daemonsets: vec![ds],
        },
    );
    assert_eq!(resources.daemonsets.daemonsets.len(), 1);
    assert_eq!(
        resources.daemonsets.status,
        crate::state::DaemonSetsLoadStatus::Loaded
    );

    let _ = resources.daemonsets.begin_refresh();
    apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::DaemonSetsLoadFailed {
            cluster_id: "prod-ctx".to_string(),
            generation: 2,
            message: "forbidden".to_string(),
        },
    );
    assert_eq!(
        resources.daemonsets.status,
        crate::state::DaemonSetsLoadStatus::Error
    );
    assert_eq!(
        resources.daemonsets.error_message.as_deref(),
        Some("forbidden")
    );
}

#[test]
fn test_connecting_while_on_daemonsets_view_dispatches_load_daemonsets() {
    use orbit_core::kubernetes::manager::ClusterSwitchOutcome;
    use orbit_core::kubernetes::models::UserProfileInfo;

    let mut switcher = ClusterSwitcherState::new();
    let mut sidebar = SidebarLayoutState::new();
    sidebar.select_view(WorkspaceView::DaemonSets);
    let mut resources = WorkspaceResourcesState::default();

    let cmds = apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ClusterConnected {
            generation: 0,
            outcome: ClusterSwitchOutcome {
                context_name: "prod-ctx".to_string(),
                healthy: true,
                k8s_version: Some("v1.31.0".to_string()),
                error_message: None,
            },
            clusters: Vec::new(),
            profile: UserProfileInfo {
                active_context: Some("prod-ctx".to_string()),
                user_name: None,
                auth_type: "None".to_string(),
                cluster_name: Some("prod".to_string()),
                server_url: Some("https://10.0.0.10:6443".to_string()),
                kubeconfig_paths: vec![],
                k8s_version: Some("v1.31.0".to_string()),
            },
            reused_connection: false,
            evicted_cluster_id: None,
        },
    );

    assert!(cmds.iter().any(|c| matches!(
        c,
        ClusterBridgeCommand::LoadDaemonSets { cluster_id, .. } if cluster_id == "prod-ctx"
    )));
}

fn make_test_job(name: &str, namespace: &str) -> orbit_core::kubernetes::models::JobInfo {
    orbit_core::kubernetes::models::JobInfo {
        kind: "Job".to_string(),
        name: name.to_string(),
        namespace: namespace.to_string(),
        status: "Succeeded".to_string(),
        completions: "1/1".to_string(),
        duration: Some("30s".to_string()),
        age: "5m".to_string(),
        images: vec!["ghcr.io/orbit/migrate:v1".to_string()],
        containers: vec![orbit_core::kubernetes::models::ContainerImageInfo {
            name: "migrate".to_string(),
            image: "ghcr.io/orbit/migrate:v1".to_string(),
        }],
        labels: Default::default(),
        annotations: Default::default(),
    }
}

#[test]
fn test_selecting_jobs_view_dispatches_load_and_applies_events() {
    let mut switcher = ClusterSwitcherState::new();
    switcher.connection_state = ClusterConnectionState::Connected {
        cluster_id: "prod-ctx".to_string(),
        display_name: "prod".to_string(),
        k8s_version: Some("v1.31.0".to_string()),
    };
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();

    let cmd = select_workspace_view_with_state(
        &switcher,
        &mut sidebar,
        &mut resources,
        WorkspaceView::Jobs,
    );
    assert_eq!(sidebar.active_view, WorkspaceView::Jobs);
    assert_eq!(
        cmd,
        Some(ClusterBridgeCommand::LoadJobs {
            cluster_id: "prod-ctx".to_string(),
            generation: 1,
        })
    );

    let job = make_test_job("db-migrate", "prod");
    apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::JobsLoaded {
            cluster_id: "prod-ctx".to_string(),
            generation: 1,
            jobs: vec![job],
        },
    );
    assert_eq!(resources.jobs.jobs.len(), 1);
    assert_eq!(resources.jobs.status, crate::state::JobsLoadStatus::Loaded);

    let _ = resources.jobs.begin_refresh();
    apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::JobsLoadFailed {
            cluster_id: "prod-ctx".to_string(),
            generation: 2,
            message: "forbidden".to_string(),
        },
    );
    assert_eq!(resources.jobs.status, crate::state::JobsLoadStatus::Error);
    assert_eq!(resources.jobs.error_message.as_deref(), Some("forbidden"));
}

#[test]
fn test_connecting_while_on_jobs_view_dispatches_load_jobs() {
    use orbit_core::kubernetes::manager::ClusterSwitchOutcome;
    use orbit_core::kubernetes::models::UserProfileInfo;

    let mut switcher = ClusterSwitcherState::new();
    let mut sidebar = SidebarLayoutState::new();
    sidebar.select_view(WorkspaceView::Jobs);
    let mut resources = WorkspaceResourcesState::default();

    let cmds = apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ClusterConnected {
            generation: 0,
            outcome: ClusterSwitchOutcome {
                context_name: "prod-ctx".to_string(),
                healthy: true,
                k8s_version: Some("v1.31.0".to_string()),
                error_message: None,
            },
            clusters: Vec::new(),
            profile: UserProfileInfo {
                active_context: Some("prod-ctx".to_string()),
                user_name: None,
                auth_type: "None".to_string(),
                cluster_name: Some("prod".to_string()),
                server_url: Some("https://10.0.0.10:6443".to_string()),
                kubeconfig_paths: vec![],
                k8s_version: Some("v1.31.0".to_string()),
            },
            reused_connection: false,
            evicted_cluster_id: None,
        },
    );

    assert!(cmds.iter().any(|c| matches!(
        c,
        ClusterBridgeCommand::LoadJobs { cluster_id, .. } if cluster_id == "prod-ctx"
    )));
}

fn make_test_cronjob(name: &str, namespace: &str) -> orbit_core::kubernetes::models::CronJobInfo {
    orbit_core::kubernetes::models::CronJobInfo {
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
fn test_selecting_cronjobs_view_dispatches_load_and_applies_events() {
    let mut switcher = ClusterSwitcherState::new();
    switcher.connection_state = ClusterConnectionState::Connected {
        cluster_id: "prod-ctx".to_string(),
        display_name: "prod".to_string(),
        k8s_version: Some("v1.31.0".to_string()),
    };
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();

    let cmd = select_workspace_view_with_state(
        &switcher,
        &mut sidebar,
        &mut resources,
        WorkspaceView::CronJobs,
    );
    assert_eq!(sidebar.active_view, WorkspaceView::CronJobs);
    assert_eq!(
        cmd,
        Some(ClusterBridgeCommand::LoadCronJobs {
            cluster_id: "prod-ctx".to_string(),
            generation: 1,
        })
    );

    let cj = make_test_cronjob("nightly-backup", "prod");
    apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::CronJobsLoaded {
            cluster_id: "prod-ctx".to_string(),
            generation: 1,
            cronjobs: vec![cj],
        },
    );
    assert_eq!(resources.cronjobs.cronjobs.len(), 1);
    assert_eq!(
        resources.cronjobs.status,
        crate::state::CronJobsLoadStatus::Loaded
    );

    let _ = resources.cronjobs.begin_refresh();
    apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::CronJobsLoadFailed {
            cluster_id: "prod-ctx".to_string(),
            generation: 2,
            message: "forbidden".to_string(),
        },
    );
    assert_eq!(
        resources.cronjobs.status,
        crate::state::CronJobsLoadStatus::Error
    );
    assert_eq!(
        resources.cronjobs.error_message.as_deref(),
        Some("forbidden")
    );
}

#[test]
fn test_connecting_while_on_cronjobs_view_dispatches_load_cronjobs() {
    use orbit_core::kubernetes::manager::ClusterSwitchOutcome;
    use orbit_core::kubernetes::models::UserProfileInfo;

    let mut switcher = ClusterSwitcherState::new();
    let mut sidebar = SidebarLayoutState::new();
    sidebar.select_view(WorkspaceView::CronJobs);
    let mut resources = WorkspaceResourcesState::default();

    let cmds = apply_cluster_event_with_workspace(
        &mut switcher,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ClusterConnected {
            generation: 0,
            outcome: ClusterSwitchOutcome {
                context_name: "prod-ctx".to_string(),
                healthy: true,
                k8s_version: Some("v1.31.0".to_string()),
                error_message: None,
            },
            clusters: Vec::new(),
            profile: UserProfileInfo {
                active_context: Some("prod-ctx".to_string()),
                user_name: None,
                auth_type: "None".to_string(),
                cluster_name: Some("prod".to_string()),
                server_url: Some("https://10.0.0.10:6443".to_string()),
                kubeconfig_paths: vec![],
                k8s_version: Some("v1.31.0".to_string()),
            },
            reused_connection: false,
            evicted_cluster_id: None,
        },
    );

    assert!(cmds.iter().any(|c| matches!(
        c,
        ClusterBridgeCommand::LoadCronJobs { cluster_id, .. } if cluster_id == "prod-ctx"
    )));
}

#[test]
fn test_is_workspace_view_loading_tracks_ingresses_status() {
    assert!(!is_workspace_view_loading(
        WorkspaceView::Ingresses,
        WorkspaceLoadingFlags {
            services: true,
            ..Default::default()
        },
    ));
    assert!(is_workspace_view_loading(
        WorkspaceView::Ingresses,
        WorkspaceLoadingFlags {
            ingresses: true,
            ..Default::default()
        },
    ));
}

#[test]
fn test_selecting_ingresses_view_dispatches_load_and_handles_events() {
    let mut state = ClusterSwitcherState::new();
    state.active_cluster_id = Some("prod-ctx".to_string());
    state.connection_state = ClusterConnectionState::Connected {
        cluster_id: "prod-ctx".to_string(),
        display_name: "Prod".to_string(),
        k8s_version: Some("v1.31.2".to_string()),
    };
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();
    let mut tabs = WorkspaceTabsState::default();
    tabs.activate_cluster("prod-ctx");

    let cmds = select_workspace_view_with_tabs(
        &state,
        &mut sidebar,
        &mut resources,
        &mut tabs,
        WorkspaceView::Ingresses,
    );
    assert_eq!(tabs.active_view(), Some(WorkspaceView::Ingresses));
    assert_eq!(sidebar.active_view, WorkspaceView::Ingresses);
    assert!(cmds.iter().any(|c| matches!(
            c,
            ClusterBridgeCommand::LoadIngresses { cluster_id, generation: 1 } if cluster_id == "prod-ctx"
        )));

    // Receiving IngressesLoaded populates state
    apply_cluster_event_with_workspace(
        &mut state,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::IngressesLoaded {
            cluster_id: "prod-ctx".to_string(),
            generation: 1,
            ingresses: vec![orbit_core::kubernetes::models::IngressInfo {
                name: "web-ingress".to_string(),
                namespace: "prod".to_string(),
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
            }],
        },
    );
    assert_eq!(
        resources.ingresses.status,
        crate::state::IngressesLoadStatus::Loaded
    );
    assert_eq!(resources.ingresses.ingresses.len(), 1);
    assert_eq!(resources.ingresses.ingresses[0].name, "web-ingress");

    // Disconnecting clears ingresses state
    apply_cluster_event_with_workspace(
        &mut state,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ConnectionError {
            generation: 0,
            cluster_id: Some("prod-ctx".to_string()),
            message: "lost connection".to_string(),
            clusters: vec![],
        },
    );
    assert_eq!(
        resources.ingresses.status,
        crate::state::IngressesLoadStatus::Idle
    );
    assert!(resources.ingresses.ingresses.is_empty());

    // Connecting while already on WorkspaceView::Ingresses dispatches LoadIngresses
    let connect_cmds = apply_cluster_event_with_workspace(
        &mut state,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ClusterConnected {
            generation: 0,
            outcome: orbit_core::kubernetes::manager::ClusterSwitchOutcome {
                context_name: "prod-ctx".to_string(),
                healthy: true,
                k8s_version: Some("v1.31.2".to_string()),
                error_message: None,
            },
            clusters: vec![],
            profile: orbit_core::kubernetes::models::UserProfileInfo {
                active_context: Some("prod-ctx".to_string()),
                cluster_name: Some("Prod".to_string()),
                server_url: None,
                user_name: None,
                auth_type: "token".to_string(),
                kubeconfig_paths: vec![],
                k8s_version: Some("v1.31.2".to_string()),
            },
            reused_connection: false,
            evicted_cluster_id: None,
        },
    );
    assert!(connect_cmds.iter().any(|c| matches!(
        c,
        ClusterBridgeCommand::LoadIngresses { cluster_id, .. } if cluster_id == "prod-ctx"
    )));
}

#[test]
fn test_is_workspace_view_loading_tracks_persistent_volumes_status() {
    assert!(!is_workspace_view_loading(
        WorkspaceView::PersistentVolumes,
        WorkspaceLoadingFlags {
            nodes: true,
            ..Default::default()
        },
    ));
    assert!(is_workspace_view_loading(
        WorkspaceView::PersistentVolumes,
        WorkspaceLoadingFlags {
            persistent_volumes: true,
            ..Default::default()
        },
    ));
}

#[test]
fn test_selecting_persistent_volumes_view_dispatches_load_and_handles_events() {
    let mut state = ClusterSwitcherState::new();
    state.active_cluster_id = Some("prod-ctx".to_string());
    state.connection_state = ClusterConnectionState::Connected {
        cluster_id: "prod-ctx".to_string(),
        display_name: "Prod".to_string(),
        k8s_version: Some("v1.31.2".to_string()),
    };
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();
    let mut tabs = WorkspaceTabsState::default();
    tabs.activate_cluster("prod-ctx");

    let cmds = select_workspace_view_with_tabs(
        &state,
        &mut sidebar,
        &mut resources,
        &mut tabs,
        WorkspaceView::PersistentVolumes,
    );
    assert_eq!(tabs.active_view(), Some(WorkspaceView::PersistentVolumes));
    assert_eq!(sidebar.active_view, WorkspaceView::PersistentVolumes);
    assert!(cmds.iter().any(|c| matches!(
            c,
            ClusterBridgeCommand::LoadPersistentVolumes { cluster_id, generation: 1 } if cluster_id == "prod-ctx"
        )));

    // Receiving PersistentVolumesLoaded populates state
    apply_cluster_event_with_workspace(
        &mut state,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::PersistentVolumesLoaded {
            cluster_id: "prod-ctx".to_string(),
            generation: 1,
            persistent_volumes: vec![orbit_core::kubernetes::models::PersistentVolumeInfo {
                name: "pv-data-01".to_string(),
                capacity: "20Gi".to_string(),
                access_mode: "ReadWriteOnce".to_string(),
                reclaim_policy: "Retain".to_string(),
                status: "Bound".to_string(),
                storage_class: "gp3".to_string(),
                age: "4d".to_string(),
                volume_mode: "Filesystem".to_string(),
                reason: None,
            }],
        },
    );
    assert_eq!(
        resources.persistent_volumes.status,
        crate::state::PersistentVolumesLoadStatus::Loaded
    );
    assert_eq!(resources.persistent_volumes.persistent_volumes.len(), 1);
    assert_eq!(
        resources.persistent_volumes.persistent_volumes[0].name,
        "pv-data-01"
    );

    // Disconnecting clears persistent_volumes state
    apply_cluster_event_with_workspace(
        &mut state,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ConnectionError {
            generation: 0,
            cluster_id: Some("prod-ctx".to_string()),
            message: "lost connection".to_string(),
            clusters: vec![],
        },
    );
    assert_eq!(
        resources.persistent_volumes.status,
        crate::state::PersistentVolumesLoadStatus::Idle
    );
    assert!(resources.persistent_volumes.persistent_volumes.is_empty());

    // Connecting while already on WorkspaceView::PersistentVolumes dispatches LoadPersistentVolumes
    let connect_cmds = apply_cluster_event_with_workspace(
        &mut state,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ClusterConnected {
            generation: 0,
            outcome: orbit_core::kubernetes::manager::ClusterSwitchOutcome {
                context_name: "prod-ctx".to_string(),
                healthy: true,
                k8s_version: Some("v1.31.2".to_string()),
                error_message: None,
            },
            clusters: vec![],
            profile: orbit_core::kubernetes::models::UserProfileInfo {
                active_context: Some("prod-ctx".to_string()),
                cluster_name: Some("Prod".to_string()),
                server_url: None,
                user_name: None,
                auth_type: "token".to_string(),
                kubeconfig_paths: vec![],
                k8s_version: Some("v1.31.2".to_string()),
            },
            reused_connection: false,
            evicted_cluster_id: None,
        },
    );
    assert!(connect_cmds.iter().any(|c| matches!(
        c,
        ClusterBridgeCommand::LoadPersistentVolumes { cluster_id, .. } if cluster_id == "prod-ctx"
    )));
}

#[test]
fn test_selecting_persistent_volume_claims_view_triggers_load_and_handles_events() {
    let mut state = ClusterSwitcherState::new();
    state.active_cluster_id = Some("prod-ctx".to_string());
    state.connection_state = ClusterConnectionState::Connected {
        cluster_id: "prod-ctx".to_string(),
        display_name: "Prod".to_string(),
        k8s_version: Some("v1.31.2".to_string()),
    };
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();
    let mut tabs = WorkspaceTabsState::default();
    tabs.activate_cluster("prod-ctx");

    let cmds = select_workspace_view_with_tabs(
        &state,
        &mut sidebar,
        &mut resources,
        &mut tabs,
        WorkspaceView::PersistentVolumeClaims,
    );
    assert_eq!(
        tabs.active_view(),
        Some(WorkspaceView::PersistentVolumeClaims)
    );
    assert_eq!(sidebar.active_view, WorkspaceView::PersistentVolumeClaims);
    assert!(cmds.iter().any(|c| matches!(
            c,
            ClusterBridgeCommand::LoadPersistentVolumeClaims { cluster_id, generation: 1 } if cluster_id == "prod-ctx"
        )));

    // Receiving PersistentVolumeClaimsLoaded populates state
    apply_cluster_event_with_workspace(
        &mut state,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::PersistentVolumeClaimsLoaded {
            cluster_id: "prod-ctx".to_string(),
            generation: 1,
            persistent_volume_claims: vec![
                orbit_core::kubernetes::models::PersistentVolumeClaimInfo {
                    name: "data-pg-0".to_string(),
                    namespace: "prod".to_string(),
                    status: "Bound".to_string(),
                    volume: "pv-data-01".to_string(),
                    capacity: "20Gi".to_string(),
                    access_mode: "ReadWriteOnce".to_string(),
                    storage_class: "gp3".to_string(),
                    age: "4d".to_string(),
                },
            ],
        },
    );
    assert_eq!(
        resources.persistent_volume_claims.status,
        crate::state::PersistentVolumeClaimsLoadStatus::Loaded
    );
    assert_eq!(
        resources
            .persistent_volume_claims
            .persistent_volume_claims
            .len(),
        1
    );
    assert_eq!(
        resources.persistent_volume_claims.persistent_volume_claims[0].name,
        "data-pg-0"
    );

    // Disconnecting clears persistent_volume_claims state
    apply_cluster_event_with_workspace(
        &mut state,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ConnectionError {
            generation: 0,
            cluster_id: Some("prod-ctx".to_string()),
            message: "lost connection".to_string(),
            clusters: vec![],
        },
    );
    assert_eq!(
        resources.persistent_volume_claims.status,
        crate::state::PersistentVolumeClaimsLoadStatus::Idle
    );
    assert!(
        resources
            .persistent_volume_claims
            .persistent_volume_claims
            .is_empty()
    );

    // Connecting while already on WorkspaceView::PersistentVolumeClaims dispatches LoadPersistentVolumeClaims
    let connect_cmds = apply_cluster_event_with_workspace(
        &mut state,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ClusterConnected {
            generation: 0,
            outcome: orbit_core::kubernetes::manager::ClusterSwitchOutcome {
                context_name: "prod-ctx".to_string(),
                healthy: true,
                k8s_version: Some("v1.31.2".to_string()),
                error_message: None,
            },
            clusters: vec![],
            profile: orbit_core::kubernetes::models::UserProfileInfo {
                active_context: Some("prod-ctx".to_string()),
                cluster_name: Some("Prod".to_string()),
                server_url: None,
                user_name: None,
                auth_type: "token".to_string(),
                kubeconfig_paths: vec![],
                k8s_version: Some("v1.31.2".to_string()),
            },
            reused_connection: false,
            evicted_cluster_id: None,
        },
    );
    assert!(connect_cmds.iter().any(|c| matches!(
            c,
            ClusterBridgeCommand::LoadPersistentVolumeClaims { cluster_id, .. } if cluster_id == "prod-ctx"
        )));
}

#[test]
fn test_network_policies_view_navigation_load_and_disconnect_lifecycle() {
    let mut state = ClusterSwitcherState::new();
    state.active_cluster_id = Some("prod-ctx".to_string());
    state.connection_state = ClusterConnectionState::Connected {
        cluster_id: "prod-ctx".to_string(),
        display_name: "Prod".to_string(),
        k8s_version: Some("v1.31.2".to_string()),
    };
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();
    let mut tabs = WorkspaceTabsState::default();
    tabs.activate_cluster("prod-ctx");

    let cmds = select_workspace_view_with_tabs(
        &state,
        &mut sidebar,
        &mut resources,
        &mut tabs,
        WorkspaceView::NetworkPolicies,
    );
    assert_eq!(tabs.active_view(), Some(WorkspaceView::NetworkPolicies));
    assert_eq!(sidebar.active_view, WorkspaceView::NetworkPolicies);
    assert!(cmds.iter().any(|c| matches!(
            c,
            ClusterBridgeCommand::LoadNetworkPolicies { cluster_id, generation: 1 } if cluster_id == "prod-ctx"
        )));

    // Receiving NetworkPoliciesLoaded populates state
    apply_cluster_event_with_workspace(
        &mut state,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::NetworkPoliciesLoaded {
            cluster_id: "prod-ctx".to_string(),
            generation: 1,
            network_policies: vec![orbit_core::kubernetes::models::PolicyInfo {
                uid: "uid-np-1".to_string(),
                name: "allow-api".to_string(),
                r#type: "Network Policy".to_string(),
                scope: "Namespaced".to_string(),
                namespace: "prod".to_string(),
                status: "Enforced".to_string(),
                mode: "Ingress, Egress".to_string(),
                violations: 0,
                last_updated: "2d".to_string(),
                description: "Pods matching: app=api".to_string(),
                rules: "policyTypes:\n- Ingress\n".to_string(),
                kind: "NetworkPolicy".to_string(),
            }],
        },
    );
    assert_eq!(
        resources.network_policies.status,
        crate::state::NetworkPoliciesLoadStatus::Loaded
    );
    assert_eq!(resources.network_policies.network_policies.len(), 1);
    assert_eq!(
        resources.network_policies.network_policies[0].name,
        "allow-api"
    );

    // Disconnecting clears network_policies state
    apply_cluster_event_with_workspace(
        &mut state,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ConnectionError {
            generation: 0,
            cluster_id: Some("prod-ctx".to_string()),
            message: "lost connection".to_string(),
            clusters: vec![],
        },
    );
    assert_eq!(
        resources.network_policies.status,
        crate::state::NetworkPoliciesLoadStatus::Idle
    );
    assert!(resources.network_policies.network_policies.is_empty());

    // Connecting while already on WorkspaceView::NetworkPolicies dispatches LoadNetworkPolicies
    let connect_cmds = apply_cluster_event_with_workspace(
        &mut state,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ClusterConnected {
            generation: 0,
            outcome: orbit_core::kubernetes::manager::ClusterSwitchOutcome {
                context_name: "prod-ctx".to_string(),
                healthy: true,
                k8s_version: Some("v1.31.2".to_string()),
                error_message: None,
            },
            clusters: vec![],
            profile: orbit_core::kubernetes::models::UserProfileInfo {
                active_context: Some("prod-ctx".to_string()),
                cluster_name: Some("Prod".to_string()),
                server_url: None,
                user_name: None,
                auth_type: "token".to_string(),
                kubeconfig_paths: vec![],
                k8s_version: Some("v1.31.2".to_string()),
            },
            reused_connection: false,
            evicted_cluster_id: None,
        },
    );
    assert!(connect_cmds.iter().any(|c| matches!(
        c,
        ClusterBridgeCommand::LoadNetworkPolicies { cluster_id, .. } if cluster_id == "prod-ctx"
    )));
}

#[test]
fn test_pod_security_view_navigation_refresh_and_connect_dispatch() {
    let mut state = ClusterSwitcherState::new();
    state.active_cluster_id = Some("prod-ctx".to_string());
    state.connection_state = ClusterConnectionState::Connected {
        cluster_id: "prod-ctx".to_string(),
        display_name: "Prod".to_string(),
        k8s_version: Some("v1.31.2".to_string()),
    };
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();
    let mut tabs = WorkspaceTabsState::default();
    tabs.activate_cluster("prod-ctx");

    let cmds = select_workspace_view_with_tabs(
        &state,
        &mut sidebar,
        &mut resources,
        &mut tabs,
        WorkspaceView::PodSecurity,
    );
    assert_eq!(sidebar.active_view, WorkspaceView::PodSecurity);
    assert!(cmds.iter().any(|c| matches!(
            c,
            ClusterBridgeCommand::LoadPodSecurity { cluster_id, generation: 1 } if cluster_id == "prod-ctx"
        )));
    assert!(is_workspace_view_loading(
        WorkspaceView::PodSecurity,
        WorkspaceLoadingFlags {
            pod_security: true,
            ..WorkspaceLoadingFlags::default()
        }
    ));

    let refresh_cmd = resources.pod_security.begin_refresh();
    assert_eq!(
        refresh_cmd,
        Some(ClusterBridgeCommand::LoadPodSecurity {
            cluster_id: "prod-ctx".to_string(),
            generation: 2,
        })
    );

    let connect_cmds = apply_cluster_event_with_workspace(
        &mut state,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ClusterConnected {
            generation: 0,
            outcome: orbit_core::kubernetes::manager::ClusterSwitchOutcome {
                context_name: "prod-ctx".to_string(),
                healthy: true,
                k8s_version: Some("v1.31.2".to_string()),
                error_message: None,
            },
            clusters: vec![],
            profile: orbit_core::kubernetes::models::UserProfileInfo {
                active_context: Some("prod-ctx".to_string()),
                cluster_name: Some("Prod".to_string()),
                server_url: None,
                user_name: None,
                auth_type: "token".to_string(),
                kubeconfig_paths: vec![],
                k8s_version: Some("v1.31.2".to_string()),
            },
            reused_connection: false,
            evicted_cluster_id: None,
        },
    );
    assert!(connect_cmds.iter().any(|c| matches!(
        c,
        ClusterBridgeCommand::LoadPodSecurity { cluster_id, .. } if cluster_id == "prod-ctx"
    )));
}

#[test]
fn test_resource_quotas_view_navigation_refresh_and_connect_dispatch() {
    let mut state = ClusterSwitcherState::new();
    state.active_cluster_id = Some("prod-ctx".to_string());
    state.connection_state = ClusterConnectionState::Connected {
        cluster_id: "prod-ctx".to_string(),
        display_name: "Prod".to_string(),
        k8s_version: Some("v1.31.2".to_string()),
    };
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();
    let mut tabs = WorkspaceTabsState::default();
    tabs.activate_cluster("prod-ctx");

    let cmds = select_workspace_view_with_tabs(
        &state,
        &mut sidebar,
        &mut resources,
        &mut tabs,
        WorkspaceView::ResourceQuotas,
    );
    assert_eq!(sidebar.active_view, WorkspaceView::ResourceQuotas);
    assert!(cmds.iter().any(|c| matches!(
            c,
            ClusterBridgeCommand::LoadResourceQuotas { cluster_id, generation: 1 } if cluster_id == "prod-ctx"
        )));
    assert!(is_workspace_view_loading(
        WorkspaceView::ResourceQuotas,
        WorkspaceLoadingFlags {
            resource_quotas: true,
            hpas: true,
            storage_classes: true,
            security_overview: true,
            admission_webhooks: true,
            ..WorkspaceLoadingFlags::default()
        }
    ));

    let refresh_cmd = resources.resource_quotas.begin_refresh();
    assert_eq!(
        refresh_cmd,
        Some(ClusterBridgeCommand::LoadResourceQuotas {
            cluster_id: "prod-ctx".to_string(),
            generation: 2,
        })
    );

    let connect_cmds = apply_cluster_event_with_workspace(
        &mut state,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ClusterConnected {
            generation: 0,
            outcome: orbit_core::kubernetes::manager::ClusterSwitchOutcome {
                context_name: "prod-ctx".to_string(),
                healthy: true,
                k8s_version: Some("v1.31.2".to_string()),
                error_message: None,
            },
            clusters: vec![],
            profile: orbit_core::kubernetes::models::UserProfileInfo {
                active_context: Some("prod-ctx".to_string()),
                cluster_name: Some("Prod".to_string()),
                server_url: None,
                user_name: None,
                auth_type: "token".to_string(),
                kubeconfig_paths: vec![],
                k8s_version: Some("v1.31.2".to_string()),
            },
            reused_connection: false,
            evicted_cluster_id: None,
        },
    );
    assert!(connect_cmds.iter().any(|c| matches!(
        c,
        ClusterBridgeCommand::LoadResourceQuotas { cluster_id, .. } if cluster_id == "prod-ctx"
    )));
}

#[test]
fn test_storage_overview_view_navigation_refresh_and_connect_dispatch() {
    let mut state = ClusterSwitcherState::new();
    state.active_cluster_id = Some("prod-ctx".to_string());
    state.connection_state = ClusterConnectionState::Connected {
        cluster_id: "prod-ctx".to_string(),
        display_name: "Prod".to_string(),
        k8s_version: Some("v1.31.2".to_string()),
    };
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();
    let mut tabs = WorkspaceTabsState::default();
    tabs.activate_cluster("prod-ctx");

    let cmds = select_workspace_view_with_tabs(
        &state,
        &mut sidebar,
        &mut resources,
        &mut tabs,
        WorkspaceView::StorageOverview,
    );
    assert_eq!(sidebar.active_view, WorkspaceView::StorageOverview);
    assert!(cmds.iter().any(|c| matches!(
            c,
            ClusterBridgeCommand::LoadStorageOverview { cluster_id, generation: 1 } if cluster_id == "prod-ctx"
        )));
    assert!(is_workspace_view_loading(
        WorkspaceView::StorageOverview,
        WorkspaceLoadingFlags {
            storage_overview: true,
            ..WorkspaceLoadingFlags::default()
        }
    ));

    let refresh_cmd = resources.storage_overview.begin_refresh();
    assert_eq!(
        refresh_cmd,
        Some(ClusterBridgeCommand::LoadStorageOverview {
            cluster_id: "prod-ctx".to_string(),
            generation: 2,
        })
    );

    let connect_cmds = apply_cluster_event_with_workspace(
        &mut state,
        &mut sidebar,
        &mut resources,
        ClusterBridgeEvent::ClusterConnected {
            generation: 0,
            outcome: orbit_core::kubernetes::manager::ClusterSwitchOutcome {
                context_name: "prod-ctx".to_string(),
                healthy: true,
                k8s_version: Some("v1.31.2".to_string()),
                error_message: None,
            },
            clusters: vec![],
            profile: orbit_core::kubernetes::models::UserProfileInfo {
                active_context: Some("prod-ctx".to_string()),
                cluster_name: Some("Prod".to_string()),
                server_url: None,
                user_name: None,
                auth_type: "token".to_string(),
                kubeconfig_paths: vec![],
                k8s_version: Some("v1.31.2".to_string()),
            },
            reused_connection: false,
            evicted_cluster_id: None,
        },
    );
    assert!(connect_cmds.iter().any(|c| matches!(
        c,
        ClusterBridgeCommand::LoadStorageOverview { cluster_id, .. } if cluster_id == "prod-ctx"
    )));
}

#[test]
fn test_focus_target_for_picker_transition_switches_between_picker_and_shell_root() {
    assert_eq!(
        focus_target_for_picker_transition(true),
        ShellFocusTarget::PickerSearch
    );
    assert_eq!(
        focus_target_for_picker_transition(false),
        ShellFocusTarget::ShellRoot
    );
}

#[test]
fn test_is_full_bleed_table_view_covers_all_24_resource_table_views() {
    let table_views = [
        WorkspaceView::Namespaces,
        WorkspaceView::Deployments,
        WorkspaceView::StatefulSets,
        WorkspaceView::DaemonSets,
        WorkspaceView::ReplicaSets,
        WorkspaceView::Jobs,
        WorkspaceView::CronJobs,
        WorkspaceView::Pods,
        WorkspaceView::Services,
        WorkspaceView::Ingresses,
        WorkspaceView::PortForward,
        WorkspaceView::ConfigMaps,
        WorkspaceView::Secrets,
        WorkspaceView::PersistentVolumes,
        WorkspaceView::PersistentVolumeClaims,
        WorkspaceView::NetworkPolicies,
        WorkspaceView::PodSecurity,
        WorkspaceView::ResourceQuotas,
        WorkspaceView::Hpas,
        WorkspaceView::StorageClasses,
        WorkspaceView::SecurityOverview,
        WorkspaceView::AdmissionWebhooks,
        WorkspaceView::Nodes,
        WorkspaceView::Events,
        WorkspaceView::CustomResourceDefinitions,
    ];
    for view in table_views {
        assert!(
            is_full_bleed_table_view(view),
            "{view:?} must render as a full-bleed table view"
        );
    }

    for non_table_view in [
        WorkspaceView::Overview,
        WorkspaceView::WorkloadsOverview,
        WorkspaceView::StorageOverview,
    ] {
        assert!(
            !is_full_bleed_table_view(non_table_view),
            "{non_table_view:?} must not render as a full-bleed table view"
        );
    }
}

#[test]
fn test_workspace_drawer_overlay_stacking_and_escape_dismissal() {
    assert!(workspace_drawer_stacks_as_overlay());

    let main_src = include_str!("../app/shell_impl/overlays.rs");
    let render_workspace_idx = main_src
        .find("fn render_workspace(")
        .expect("render_workspace must exist");
    let render_workspace_body = &main_src[render_workspace_idx..];
    assert!(
        render_workspace_body.contains(".relative()"),
        "render_workspace must attach .relative() to stack the drawer as an overlay"
    );
    assert!(
        render_workspace_body.contains(".child(workspace_main)"),
        "render_workspace must render workspace_main as the flex child"
    );
    assert!(
        !render_workspace_body.contains(".when_some(drawer, |el, panel| el.child(panel))"),
        "render_workspace must not mount legacy inline drawer overlay (delegated to gpui-kit Sheet)"
    );
    let render_rs = include_str!("../app/render.rs");
    assert!(
        render_rs.contains("self.sync_window_sheet(window, cx);"),
        "OrbitShell::render must coordinate drawers via sync_window_sheet"
    );

    use crate::components::ResourceDrawerTabId;

    let mut drawer = ResourceDrawerState::default();
    let target = ResourceDrawerTarget::Deployment {
        name: "api".to_string(),
        namespace: "default".to_string(),
    };
    let _ = drawer.open_or_switch(Some("ctx-a"), target, ResourceDrawerTabId::Overview);
    assert!(drawer.is_open);

    use crate::state::PickerKeyAction;
    let mut tabs = WorkspaceTabsState::default();
    tabs.open_picker();
    let picker_action = tabs.handle_picker_key("escape", None, false);
    assert_eq!(picker_action, PickerKeyAction::Closed);
    assert!(!tabs.picker_open);
    assert!(drawer.is_open);

    let mut deployments = DeploymentsState::default();
    deployments.table.toggle_sort("name");
    let sort_before = deployments.table.sort.clone();
    drawer.close();
    assert!(!drawer.is_open);
    assert_eq!(deployments.table.sort, sort_before);
}

#[test]
fn test_disconnect_resets_workspace_tabs_drawer_sidebar_and_resource_caches_without_stale_data() {
    use crate::components::ResourceDrawerTabId;

    let mut state = ClusterSwitcherState::new();
    let mut sidebar = SidebarLayoutState::new();
    let mut resources = WorkspaceResourcesState::default();
    let mut tabs = WorkspaceTabsState::default();
    let mut drawer = ResourceDrawerState::default();

    let clusters = vec![orbit_core::kubernetes::models::ClusterInfo {
        id: "ctx-a".to_string(),
        name: "ctx-a".to_string(),
        alias: None,
        server_url: Some("https://10.0.0.1".to_string()),
        status: "connected".to_string(),
        tags: Vec::new(),
        color: None,
        description: None,
        safe_mode: false,
    }];
    let profile = orbit_core::kubernetes::models::UserProfileInfo {
        user_name: Some("admin".to_string()),
        cluster_name: Some("ctx-a".to_string()),
        active_context: Some("ctx-a".to_string()),
        auth_type: "token".to_string(),
        server_url: Some("https://10.0.0.1".to_string()),
        k8s_version: Some("v1.31.2".to_string()),
        kubeconfig_paths: Vec::new(),
    };

    let _ = apply_cluster_event_with_tabs(
        &mut state,
        &mut sidebar,
        &mut resources,
        &mut tabs,
        ClusterBridgeEvent::ClusterConnected {
            generation: 0,
            outcome: orbit_core::kubernetes::manager::ClusterSwitchOutcome {
                context_name: "ctx-a".to_string(),
                healthy: true,
                k8s_version: Some("v1.31.2".to_string()),
                error_message: None,
            },
            clusters: clusters.clone(),
            profile,
            reused_connection: false,
            evicted_cluster_id: None,
        },
    );
    sidebar.select_view(WorkspaceView::Pods);
    let _ = resources.pods.begin_load_for_cluster("ctx-a");
    let gen_before = resources.pods.generation;
    let _ = drawer.open_or_switch(
        Some("ctx-a"),
        ResourceDrawerTarget::Deployment {
            name: "web".to_string(),
            namespace: "default".to_string(),
        },
        ResourceDrawerTabId::Overview,
    );
    assert!(tabs.active_cluster_id().is_some());
    assert!(drawer.is_open);

    let cmd = disconnect_cluster_with_state(
        &mut state,
        &mut sidebar,
        &mut resources,
        &mut tabs,
        &mut drawer,
    );
    assert_eq!(
        cmd,
        Some(ClusterBridgeCommand::DisconnectCluster {
            cluster_id: Some("ctx-a".to_string()),
            generation: 1,
        })
    );
    assert!(state.active_cluster_id.is_none());
    assert_eq!(state.connection_state, ClusterConnectionState::Disconnected);
    assert_eq!(sidebar.active_category, SidebarCategory::Clusters);
    assert!(tabs.active_cluster_id().is_none());
    assert!(tabs.activate_cluster("ctx-a").is_some());
    tabs.clear_active_cluster();
    assert!(!drawer.is_open);

    // Late PodsLoaded from the old generation must be ignored
    let _ = apply_cluster_event_with_tabs(
        &mut state,
        &mut sidebar,
        &mut resources,
        &mut tabs,
        ClusterBridgeEvent::PodsLoaded {
            cluster_id: "ctx-a".to_string(),
            generation: gen_before,
            pods: Vec::new(),
        },
    );
    assert!(resources.pods.pods.is_empty());

    // ClusterDisconnected event keeps tabs cleared and sidebar on Clusters
    let _ = apply_cluster_event_with_tabs(
        &mut state,
        &mut sidebar,
        &mut resources,
        &mut tabs,
        ClusterBridgeEvent::ClusterDisconnected {
            generation: 0,
            previous_cluster_id: Some("ctx-a".to_string()),
            clusters,
            next_active_cluster_id: None,
    next_active_profile: None,
},
    );
    assert!(tabs.active_cluster_id().is_none());
    assert_eq!(sidebar.active_category, SidebarCategory::Clusters);
}

#[test]
fn test_build_cluster_sidebar_context_menu_entries_for_active_and_inactive_clusters() {
    let inactive = build_cluster_sidebar_context_menu_entries(
        false,
        false,
        |_w, _cx| {},
        |_w, _cx| {},
        |_w, _cx| {},
    );
    assert_eq!(inactive.len(), 1);
    match &inactive[0] {
        ContextMenuEntry::Item(item) => {
            assert_eq!(item.label.as_ref(), "Connect");
            assert!(!item.danger);
        }
        ContextMenuEntry::Separator => panic!("expected Connect item"),
    }

    let active = build_cluster_sidebar_context_menu_entries(
        true,
        true,
        |_w, _cx| {},
        |_w, _cx| {},
        |_w, _cx| {},
    );
    assert_eq!(active.len(), 3);
    match &active[0] {
        ContextMenuEntry::Item(item) => {
            assert_eq!(item.label.as_ref(), "Reconnect");
            assert!(!item.disabled);
            assert!(!item.danger);
        }
        ContextMenuEntry::Separator => panic!("expected Reconnect item"),
    }
    assert!(matches!(active[1], ContextMenuEntry::Separator));
    match &active[2] {
        ContextMenuEntry::Item(item) => {
            assert_eq!(item.label.as_ref(), "Disconnect");
            assert!(item.danger);
            assert!(item.on_select.is_some());
        }
        ContextMenuEntry::Separator => panic!("expected Disconnect item"),
    }
}

#[test]
fn test_header_dropdown_and_sidebar_wire_disconnect_action() {
    let mut state = ClusterSwitcherState::new();
    assert!(!dropdown_can_disconnect(&state));

    state.connection_state = ClusterConnectionState::Connecting {
        cluster_id: "ctx-1".to_string(),
        display_name: "Ctx 1".to_string(),
    };
    assert!(dropdown_can_disconnect(&state));

    state.connection_state = ClusterConnectionState::Unreachable {
        cluster_id: "ctx-1".to_string(),
        display_name: "Ctx 1".to_string(),
        server_url: None,
        error_message: "down".to_string(),
    };
    assert!(dropdown_can_disconnect(&state));

    state.connection_state = ClusterConnectionState::Error {
        cluster_id: None,
        display_name: None,
        error_message: "bridge error".to_string(),
    };
    assert!(!dropdown_can_disconnect(&state));

    state.connection_state = ClusterConnectionState::Error {
        cluster_id: Some("ctx-1".to_string()),
        display_name: Some("Ctx 1".to_string()),
        error_message: "bad cert".to_string(),
    };
    assert!(dropdown_can_disconnect(&state));

    state.active_cluster_id = Some("ctx-1".to_string());
    state.connection_state = ClusterConnectionState::Connected {
        cluster_id: "ctx-1".to_string(),
        display_name: "Ctx 1".to_string(),
        k8s_version: None,
    };
    assert!(dropdown_can_disconnect(&state));
}

#[derive(Default)]
struct TestWorkloadActionTargets {
    drawer: ResourceDrawerState,
    resources: WorkspaceResourcesState,
}

impl TestWorkloadActionTargets {
    fn with_cluster(cluster_id: &str) -> Self {
        let mut this = Self::default();
        let cid = Some(cluster_id.to_string());
        this.resources.deployments.cluster_id = cid.clone();
        this.resources.statefulsets.cluster_id = cid.clone();
        this.resources.daemonsets.cluster_id = cid.clone();
        this.resources.replicasets.cluster_id = cid.clone();
        this.resources.pods.cluster_id = cid.clone();
        this.resources.cronjobs.cluster_id = cid.clone();
        this.resources.jobs.cluster_id = cid.clone();
        this.resources.services.cluster_id = cid.clone();
        this.resources.ingresses.cluster_id = cid.clone();
        this.resources.configmaps.cluster_id = cid.clone();
        this.resources.secrets.cluster_id = cid.clone();
        this.resources.network_policies.cluster_id = cid.clone();
        this.resources.resource_quotas.cluster_id = cid.clone();
        this.resources.namespaces.cluster_id = cid.clone();
        this.resources.persistent_volumes.cluster_id = cid.clone();
        this.resources.persistent_volume_claims.cluster_id = cid.clone();
        this.resources.nodes.cluster_id = cid.clone();
        this.resources.events.cluster_id = cid;
        this
    }
}

#[test]
fn test_workload_action_succeeded_closes_modal_shows_toast_and_queues_targeted_refresh() {
    let mut modal = WorkloadActionModalState::default();
    modal.open_scale("prod", "Deployment", "default", "web", 3);
    modal.set_submitting(true);
    let mut toast = ActionToastState::default();

    let mut targets = TestWorkloadActionTargets::with_cluster("prod-ctx");
    targets.resources.deployments.deployments =
        vec![orbit_core::kubernetes::models::DeploymentInfo {
            kind: "Deployment".to_string(),
            name: "web".to_string(),
            namespace: "default".to_string(),
            status: "Running".to_string(),
            replicas: orbit_core::kubernetes::models::Replicas {
                current: 3,
                desired: 3,
            },
            up_to_date: 3,
            available: 3,
            strategy: None,
            images: Vec::new(),
            containers: Vec::new(),
            age: "1d".to_string(),
            conditions: None,
            min_ready_seconds: 0,
            revision_history: None,
            labels: Default::default(),
            annotations: Default::default(),
            ports: Vec::new(),
            paused: false,
        }];

    let scale_event = ClusterBridgeEvent::WorkloadActionSucceeded {
        cluster_id: "prod-ctx".to_string(),
        action: WorkloadActionKind::Scale,
        kind: "Deployment".to_string(),
        namespace: "default".to_string(),
        name: "web".to_string(),
        message: "Scaled Deployment 'default/web' to 5 replica(s).".to_string(),
    };
    let res = apply_workload_action_event(
        Some("prod-ctx"),
        &mut modal,
        &mut toast,
        &mut targets.drawer,
        &mut targets.resources,
        &scale_event,
    )
    .expect("should handle success event");

    assert!(!modal.is_open());
    assert_eq!(res.1, ActionToastKind::Success);
    assert!(toast.current().is_some());
    assert_eq!(
        targets.resources.deployments.deployments.len(),
        1,
        "existing rows must not be cleared"
    );
    assert!(
        !targets.resources.deployments.table.loading,
        "in-place refresh must not show skeleton"
    );
    assert!(matches!(
        res.2.as_slice(),
        [ClusterBridgeCommand::LoadDeployments { cluster_id, .. }] if cluster_id == "prod-ctx"
    ));

    let ds_event = ClusterBridgeEvent::WorkloadActionSucceeded {
        cluster_id: "prod-ctx".to_string(),
        action: WorkloadActionKind::Restart,
        kind: "DaemonSet".to_string(),
        namespace: "kube-system".to_string(),
        name: "fluentd".to_string(),
        message: "Restarted".to_string(),
    };
    let ds_res = apply_workload_action_event(
        Some("prod-ctx"),
        &mut modal,
        &mut toast,
        &mut targets.drawer,
        &mut targets.resources,
        &ds_event,
    )
    .unwrap();
    assert!(matches!(
        ds_res.2.as_slice(),
        [ClusterBridgeCommand::LoadDaemonSets { .. }]
    ));

    let pod_event = ClusterBridgeEvent::WorkloadActionSucceeded {
        cluster_id: "prod-ctx".to_string(),
        action: WorkloadActionKind::RestartPod,
        kind: "Pod".to_string(),
        namespace: "default".to_string(),
        name: "api-0".to_string(),
        message: "Restarted pod".to_string(),
    };
    let pod_res = apply_workload_action_event(
        Some("prod-ctx"),
        &mut modal,
        &mut toast,
        &mut targets.drawer,
        &mut targets.resources,
        &pod_event,
    )
    .unwrap();
    assert!(matches!(
        pod_res.2.as_slice(),
        [ClusterBridgeCommand::LoadPods { .. }]
    ));

    let cj_event = ClusterBridgeEvent::WorkloadActionSucceeded {
        cluster_id: "prod-ctx".to_string(),
        action: WorkloadActionKind::TriggerCronJob,
        kind: "CronJob".to_string(),
        namespace: "batch".to_string(),
        name: "nightly".to_string(),
        message: "Triggered".to_string(),
    };
    let cj_res = apply_workload_action_event(
        Some("prod-ctx"),
        &mut modal,
        &mut toast,
        &mut targets.drawer,
        &mut targets.resources,
        &cj_event,
    )
    .unwrap();
    assert!(matches!(
        cj_res.2.as_slice(),
        [ClusterBridgeCommand::LoadCronJobs { .. }]
    ));
}

#[test]
fn test_workload_action_failed_shows_error_and_clears_submitting_without_dropping_rows() {
    let mut modal = WorkloadActionModalState::default();
    modal.open_scale("prod", "Deployment", "default", "web", 3);
    modal.set_submitting(true);
    let mut toast = ActionToastState::default();

    let mut targets = TestWorkloadActionTargets::with_cluster("prod-ctx");
    targets.resources.deployments.deployments =
        vec![orbit_core::kubernetes::models::DeploymentInfo {
            kind: "Deployment".to_string(),
            name: "web".to_string(),
            namespace: "default".to_string(),
            status: "Running".to_string(),
            replicas: orbit_core::kubernetes::models::Replicas {
                current: 3,
                desired: 3,
            },
            up_to_date: 3,
            available: 3,
            strategy: None,
            images: Vec::new(),
            containers: Vec::new(),
            age: "1d".to_string(),
            conditions: None,
            min_ready_seconds: 0,
            revision_history: None,
            labels: Default::default(),
            annotations: Default::default(),
            ports: Vec::new(),
            paused: false,
        }];

    let failed_event = ClusterBridgeEvent::WorkloadActionFailed {
        cluster_id: "prod-ctx".to_string(),
        action: WorkloadActionKind::Scale,
        kind: "Deployment".to_string(),
        namespace: "default".to_string(),
        name: "web".to_string(),
        message: "Forbidden: RBAC denied".to_string(),
    };
    let res = apply_workload_action_event(
        Some("prod-ctx"),
        &mut modal,
        &mut toast,
        &mut targets.drawer,
        &mut targets.resources,
        &failed_event,
    )
    .expect("should handle failure event");

    assert!(modal.is_open());
    match &modal.dialog {
        WorkloadActionDialogState::Scale(scale) => {
            assert!(!scale.submitting);
            assert_eq!(scale.error.as_deref(), Some("Forbidden: RBAC denied"));
        }
        other => panic!("expected Scale modal, got {other:?}"),
    }
    assert_eq!(res.1, ActionToastKind::Error);
    assert!(res.2.is_empty());
    assert_eq!(targets.resources.deployments.deployments.len(), 1);
}

#[test]
fn test_workload_action_update_image_toast_and_refresh() {
    let mut modal = WorkloadActionModalState::default();
    let mut toast = ActionToastState::default();
    let mut targets = TestWorkloadActionTargets::with_cluster("prod-ctx");
    targets.resources.deployments.deployments =
        vec![orbit_core::kubernetes::models::DeploymentInfo {
            kind: "Deployment".to_string(),
            name: "web".to_string(),
            namespace: "default".to_string(),
            status: "Running".to_string(),
            replicas: orbit_core::kubernetes::models::Replicas {
                current: 1,
                desired: 1,
            },
            up_to_date: 1,
            available: 1,
            strategy: None,
            images: vec!["nginx:1.25".to_string()],
            containers: vec![orbit_core::kubernetes::models::ContainerImageInfo {
                name: "app".to_string(),
                image: "nginx:1.25".to_string(),
            }],
            age: "1m".to_string(),
            conditions: None,
            min_ready_seconds: 0,
            revision_history: None,
            labels: Default::default(),
            annotations: Default::default(),
            ports: Vec::new(),
            paused: false,
        }];

    let ok_event = ClusterBridgeEvent::WorkloadActionSucceeded {
        cluster_id: "prod-ctx".to_string(),
        action: WorkloadActionKind::UpdateImage,
        kind: "Deployment".to_string(),
        namespace: "default".to_string(),
        name: "web".to_string(),
        message: "Updated Deployment 'default/web' container 'app' image to 'nginx:1.27'."
            .to_string(),
    };
    let ok_res = apply_workload_action_event(
        Some("prod-ctx"),
        &mut modal,
        &mut toast,
        &mut targets.drawer,
        &mut targets.resources,
        &ok_event,
    )
    .expect("should handle update image success");
    assert_eq!(ok_res.1, ActionToastKind::Success);
    assert_eq!(
        toast.current().map(|t| t.title.as_str()),
        Some("Updated Deployment Image")
    );
    assert!(matches!(
        ok_res.2.as_slice(),
        [ClusterBridgeCommand::LoadDeployments { cluster_id, .. }] if cluster_id == "prod-ctx"
    ));

    let err_event = ClusterBridgeEvent::WorkloadActionFailed {
        cluster_id: "prod-ctx".to_string(),
        action: WorkloadActionKind::UpdateImage,
        kind: "Deployment".to_string(),
        namespace: "default".to_string(),
        name: "web".to_string(),
        message: "Forbidden: RBAC denied".to_string(),
    };
    let err_res = apply_workload_action_event(
        Some("prod-ctx"),
        &mut modal,
        &mut toast,
        &mut targets.drawer,
        &mut targets.resources,
        &err_event,
    )
    .expect("should handle update image failure");
    assert_eq!(err_res.1, ActionToastKind::Error);
    assert_eq!(
        toast.current().map(|t| t.title.as_str()),
        Some("Update Deployment Image Failed")
    );
    assert!(err_res.2.is_empty());
}

#[test]
fn test_disconnect_resets_workload_action_modal_and_toast() {
    let mut modal = WorkloadActionModalState::default();
    modal.open_confirm(
        "prod",
        WorkloadActionKind::Restart,
        "Deployment",
        "default",
        "web",
    );
    let mut toast = ActionToastState::default();
    toast.show_success("Scaled", "Done");

    let mut targets = TestWorkloadActionTargets::default();

    let disconnect_event = ClusterBridgeEvent::ClusterDisconnected {
        generation: 0,
        previous_cluster_id: Some("prod-ctx".to_string()),
        clusters: Vec::new(),
        next_active_cluster_id: None,
    next_active_profile: None,
};
    assert!(
        apply_workload_action_event(
            Some("prod-ctx"),
            &mut modal,
            &mut toast,
            &mut targets.drawer,
            &mut targets.resources,
            &disconnect_event,
        )
        .is_none()
    );
    assert!(!modal.is_open());
    assert!(toast.current().is_none());
}

#[test]
fn test_apply_delete_succeeded_refreshes_resource_and_closes_matching_drawer() {
    let mut modal = WorkloadActionModalState::default();
    modal.open_confirm("prod", WorkloadActionKind::Delete, "Service", "prod", "api");
    modal.set_submitting(true);
    let mut toast = ActionToastState::default();
    let mut targets = TestWorkloadActionTargets::with_cluster("prod-ctx");

    targets.drawer.open_or_switch(
        Some("prod-ctx"),
        ResourceDrawerTarget::Service {
            name: "api".to_string(),
            namespace: "prod".to_string(),
        },
        ResourceDrawerTabId::Overview,
    );
    assert!(targets.drawer.is_open);

    let delete_svc_event = ClusterBridgeEvent::WorkloadActionSucceeded {
        cluster_id: "prod-ctx".to_string(),
        action: WorkloadActionKind::Delete,
        kind: "Service".to_string(),
        namespace: "prod".to_string(),
        name: "api".to_string(),
        message: "Deleted Service 'prod/api'.".to_string(),
    };
    let res = apply_workload_action_event(
        Some("prod-ctx"),
        &mut modal,
        &mut toast,
        &mut targets.drawer,
        &mut targets.resources,
        &delete_svc_event,
    )
    .expect("should handle delete success");

    assert!(!modal.is_open());
    assert!(!targets.drawer.is_open);
    assert_eq!(res.1, ActionToastKind::Success);
    assert!(matches!(
        res.2.as_slice(),
        [ClusterBridgeCommand::LoadServices { cluster_id, .. }] if cluster_id == "prod-ctx"
    ));

    targets.drawer.open_or_switch(
        Some("prod-ctx"),
        ResourceDrawerTarget::Node {
            name: "worker-2".to_string(),
        },
        ResourceDrawerTabId::Overview,
    );
    let delete_node_event = ClusterBridgeEvent::WorkloadActionSucceeded {
        cluster_id: "prod-ctx".to_string(),
        action: WorkloadActionKind::Delete,
        kind: "Node".to_string(),
        namespace: "".to_string(),
        name: "worker-1".to_string(),
        message: "Deleted Node 'worker-1'.".to_string(),
    };
    let node_res = apply_workload_action_event(
        Some("prod-ctx"),
        &mut modal,
        &mut toast,
        &mut targets.drawer,
        &mut targets.resources,
        &delete_node_event,
    )
    .expect("should handle cluster-scoped delete success");
    assert!(
        targets.drawer.is_open,
        "non-matching drawer target must stay open"
    );
    assert!(matches!(
        node_res.2.as_slice(),
        [ClusterBridgeCommand::LoadNodes { cluster_id, .. }] if cluster_id == "prod-ctx"
    ));
}

#[test]
fn test_apply_delete_failed_sets_modal_error_without_stale_loading() {
    let mut modal = WorkloadActionModalState::default();
    modal.open_confirm(
        "prod",
        WorkloadActionKind::Delete,
        "Pod",
        "default",
        "web-0",
    );
    modal.set_submitting(true);
    let mut toast = ActionToastState::default();
    let mut targets = TestWorkloadActionTargets::with_cluster("prod-ctx");

    let failed_event = ClusterBridgeEvent::WorkloadActionFailed {
        cluster_id: "prod-ctx".to_string(),
        action: WorkloadActionKind::Delete,
        kind: "Pod".to_string(),
        namespace: "default".to_string(),
        name: "web-0".to_string(),
        message: "Permission denied: pods \"web-0\" is forbidden".to_string(),
    };
    let res = apply_workload_action_event(
        Some("prod-ctx"),
        &mut modal,
        &mut toast,
        &mut targets.drawer,
        &mut targets.resources,
        &failed_event,
    )
    .expect("should handle delete failure");

    assert!(modal.is_open());
    match &modal.dialog {
        WorkloadActionDialogState::Confirm(confirm) => {
            assert!(!confirm.dialog.submitting);
            assert_eq!(
                confirm.dialog.error.as_deref(),
                Some("Permission denied: pods \"web-0\" is forbidden")
            );
            assert!(confirm.can_submit());
        }
        other => panic!("expected Confirm modal, got {other:?}"),
    }
    assert_eq!(res.1, ActionToastKind::Error);
    assert!(res.2.is_empty());
}

#[test]
fn test_open_and_close_logs_tab_dispatches_start_and_stop_log_stream() {
    let mut tabs = WorkspaceTabsState::new();
    tabs.activate_cluster("prod");
    let mut log_tabs = HashMap::new();
    let mut next_id = 1_u64;

    let cmd1 = open_logs_tab_in_state(
        &mut tabs,
        &mut log_tabs,
        &mut next_id,
        Some("prod"),
        "Deployment",
        "default",
        "api",
    );
    assert!(matches!(
        cmd1,
        Some(ClusterBridgeCommand::StartLogStream {
            stream_id: 1,
            tail_lines: 50,
            since_seconds: None,
            previous: false,
            include_unavailable_pods: false,
            ..
        })
    ));
    assert_eq!(log_tabs.len(), 1);

    // Re-opening same target focuses without starting a duplicate stream
    let cmd2 = open_logs_tab_in_state(
        &mut tabs,
        &mut log_tabs,
        &mut next_id,
        Some("prod"),
        "Deployment",
        "default",
        "api",
    );
    assert!(cmd2.is_none());
    assert_eq!(log_tabs.len(), 1);

    let target = LogsTabTarget {
        kind: "Deployment".to_string(),
        namespace: "default".to_string(),
        name: "api".to_string(),
    };
    let closed = tabs.close_tab(WorkspaceTab::Logs(target));
    let stop_cmds = cleanup_closed_log_tabs_in_state(&mut log_tabs, closed.logs);
    assert_eq!(
        stop_cmds,
        vec![ClusterBridgeCommand::StopLogStream { stream_id: 1 }]
    );
    assert!(log_tabs.is_empty());
}

#[test]
fn test_apply_log_bridge_events_updates_tab_state_and_ignores_stale_stream_id() {
    let mut tabs = WorkspaceTabsState::new();
    tabs.activate_cluster("prod");
    let mut log_tabs = HashMap::new();
    let mut next_id = 10_u64;
    let _ = open_logs_tab_in_state(
        &mut tabs,
        &mut log_tabs,
        &mut next_id,
        Some("prod"),
        "Pod",
        "default",
        "web-0",
    );

    let target = LogsTabTarget {
        kind: "Pod".to_string(),
        namespace: "default".to_string(),
        name: "web-0".to_string(),
    };

    apply_log_bridge_event(
        &mut log_tabs,
        Some("prod"),
        &ClusterBridgeEvent::LogTargetsResolved {
            cluster_id: "prod".to_string(),
            stream_id: 10,
            pods: vec![orbit_core::kubernetes::logs::WorkloadPodTarget {
                name: "web-0".to_string(),
                containers: vec!["app".to_string()],
                phase: "Running".to_string(),
                is_terminating: false,
                is_available: true,
            }],
            active_pod_count: 1,
            excluded_unavailable_count: 2,
        },
    );
    apply_log_bridge_event(
        &mut log_tabs,
        Some("prod"),
        &ClusterBridgeEvent::LogLinesReceived {
            cluster_id: "prod".to_string(),
            stream_id: 10,
            pod: "web-0".to_string(),
            container: "app".to_string(),
            lines: vec!["2026-11-25T12:00:00Z ready".to_string()],
        },
    );
    // Stale stream_id should be ignored
    apply_log_bridge_event(
        &mut log_tabs,
        Some("prod"),
        &ClusterBridgeEvent::LogLinesReceived {
            cluster_id: "prod".to_string(),
            stream_id: 999,
            pod: "web-0".to_string(),
            container: "app".to_string(),
            lines: vec!["stale".to_string()],
        },
    );

    let state = &log_tabs[&target];
    assert_eq!(state.excluded_unavailable_count, 2);
    assert_eq!(state.entries.len(), 1);
    assert_eq!(state.entries[0].message, "ready");
}

#[test]
fn test_apply_log_bridge_event_connected_clears_error_banner() {
    let mut tabs = WorkspaceTabsState::new();
    tabs.activate_cluster("prod");
    let mut log_tabs = HashMap::new();
    let mut next_id = 10_u64;
    let _ = open_logs_tab_in_state(
        &mut tabs,
        &mut log_tabs,
        &mut next_id,
        Some("prod"),
        "Pod",
        "default",
        "web-0",
    );

    let target = LogsTabTarget {
        kind: "Pod".to_string(),
        namespace: "default".to_string(),
        name: "web-0".to_string(),
    };

    if let Some(state) = log_tabs.get_mut(&target) {
        state.status_message = Some("reconnecting in 2s...".to_string());
        state.status_is_error = true;
        state.is_streaming = false;
    }

    let outcome = apply_log_bridge_event(
        &mut log_tabs,
        Some("prod"),
        &ClusterBridgeEvent::LogStreamConnected {
            cluster_id: "prod".to_string(),
            stream_id: 10,
        },
    );

    assert_eq!(outcome.updated_target, Some(target.clone()));
    let state = &log_tabs[&target];
    assert_eq!(state.status_message, None);
    assert!(!state.status_is_error);
    assert!(state.is_streaming);
}

#[test]
fn test_apply_log_bridge_event_handles_log_lines_batch_and_returns_target() {
    use crate::state::LogLineChunk;

    let mut tabs = WorkspaceTabsState::new();
    tabs.activate_cluster("prod");
    let mut log_tabs = HashMap::new();
    let mut next_id = 10_u64;
    let _ = open_logs_tab_in_state(
        &mut tabs,
        &mut log_tabs,
        &mut next_id,
        Some("prod"),
        "Deployment",
        "default",
        "api",
    );
    let target = LogsTabTarget {
        kind: "Deployment".to_string(),
        namespace: "default".to_string(),
        name: "api".to_string(),
    };

    let outcome = apply_log_bridge_event(
        &mut log_tabs,
        Some("prod"),
        &ClusterBridgeEvent::LogLinesBatch {
            cluster_id: "prod".to_string(),
            stream_id: 10,
            chunks: vec![
                LogLineChunk {
                    pod: "api-1".to_string(),
                    container: "app".to_string(),
                    lines: vec!["line 1".to_string()],
                },
                LogLineChunk {
                    pod: "api-2".to_string(),
                    container: "app".to_string(),
                    lines: vec!["line 2".to_string()],
                },
            ],
        },
    );

    assert_eq!(
        outcome,
        LogBridgeApplyOutcome {
            updated_target: Some(target.clone()),
            is_streaming_lines: true,
        }
    );
    assert_eq!(log_tabs[&target].entries.len(), 2);
}

#[test]
fn test_log_lines_batch_pacing_and_active_tab_notification_gating() {
    let target_a = LogsTabTarget {
        kind: "Pod".to_string(),
        namespace: "default".to_string(),
        name: "web-0".to_string(),
    };
    let target_b = LogsTabTarget {
        kind: "Pod".to_string(),
        namespace: "default".to_string(),
        name: "web-1".to_string(),
    };
    let active_tab = WorkspaceTab::Logs(target_a.clone());

    let active_outcome = LogBridgeApplyOutcome {
        updated_target: Some(target_a),
        is_streaming_lines: true,
    };
    assert!(log_event_affects_active_tab(
        Some(&active_tab),
        &active_outcome
    ));

    let background_outcome = LogBridgeApplyOutcome {
        updated_target: Some(target_b),
        is_streaming_lines: true,
    };
    assert!(!log_event_affects_active_tab(
        Some(&active_tab),
        &background_outcome
    ));
}

#[test]
fn test_disconnect_cluster_clears_log_tabs_and_stops_streams() {
    let mut tabs = WorkspaceTabsState::new();
    tabs.activate_cluster("prod");
    let mut log_tabs = HashMap::new();
    let mut next_id = 5_u64;
    let _ = open_logs_tab_in_state(
        &mut tabs,
        &mut log_tabs,
        &mut next_id,
        Some("prod"),
        "Job",
        "batch",
        "nightly",
    );

    let stop_cmds = clear_all_log_tabs_in_state(&mut tabs, &mut log_tabs);
    assert_eq!(
        stop_cmds,
        vec![ClusterBridgeCommand::StopLogStream { stream_id: 5 }]
    );
    assert!(log_tabs.is_empty());
    assert!(tabs.open_tabs().iter().all(|t| t.as_logs().is_none()));
}

#[test]
fn test_port_forward_view_loading_flag_and_tab_selection_dispatches_load() {
    assert!(!is_workspace_view_loading(
        WorkspaceView::PortForward,
        WorkspaceLoadingFlags::default()
    ));
    assert!(is_workspace_view_loading(
        WorkspaceView::PortForward,
        WorkspaceLoadingFlags {
            port_forwards: true,
            ..WorkspaceLoadingFlags::default()
        }
    ));

    let mut tabs = WorkspaceTabsState::new();
    tabs.activate_cluster("prod");
    tabs.open_tab(WorkspaceView::PortForward);
    assert_eq!(tabs.active_view(), Some(WorkspaceView::PortForward));

    let mut pf_state = PortForwardsState::default();
    assert!(pf_state.needs_load_for_cluster("prod"));
    let cmd = pf_state.begin_load_for_cluster("prod");
    assert_eq!(
        cmd,
        ClusterBridgeCommand::LoadPortForwards {
            cluster_id: "prod".to_string(),
            generation: 1,
        }
    );
}

#[test]
fn test_cluster_disconnect_resets_port_forwards_state_and_closes_modal() {
    let mut pf_state = PortForwardsState::default();
    let _ = pf_state.begin_load_for_cluster("prod");
    let pf = orbit_core::kubernetes::port_forward::PersistedPortForward {
        id: "default/Service/api:8080:80".to_string(),
        cluster_id: "prod".to_string(),
        namespace: "default".to_string(),
        kind: "Service".to_string(),
        name: "api".to_string(),
        local_port: 8080,
        remote_port: 80,
    };
    assert!(pf_state.apply_loaded("prod", 1, vec![pf]));

    let mut modal = Some(PortForwardModalState::new_targeted(
        "prod",
        "prod",
        "default",
        "Service",
        "api",
        vec![80],
        Vec::new(),
    ));
    let mut toast = ActionToastState::default();

    let _ = apply_port_forward_event(
        &mut pf_state,
        &mut modal,
        &mut toast,
        &ClusterBridgeEvent::ClusterDisconnected {
            generation: 0,
            previous_cluster_id: Some("prod".to_string()),
            clusters: Vec::new(),
            next_active_cluster_id: None,
    next_active_profile: None,
},
    );

    assert!(pf_state.cluster_id.is_none());
    assert!(pf_state.port_forwards.is_empty());
    assert!(modal.is_none());
}

#[test]
fn test_port_forward_events_update_shell_state_and_toast() {
    let mut pf_state = PortForwardsState::default();
    let _ = pf_state.begin_load_for_cluster("prod");
    let mut modal = Some(PortForwardModalState::new_targeted(
        "prod",
        "prod",
        "default",
        "Deployment",
        "api",
        vec![8080],
        Vec::new(),
    ));
    let mut toast = ActionToastState::default();

    let pf = orbit_core::kubernetes::port_forward::PersistedPortForward {
        id: "default/Deployment/api:8080:80".to_string(),
        cluster_id: "prod".to_string(),
        namespace: "default".to_string(),
        kind: "Deployment".to_string(),
        name: "api".to_string(),
        local_port: 8080,
        remote_port: 80,
    };

    let started = apply_port_forward_event(
        &mut pf_state,
        &mut modal,
        &mut toast,
        &ClusterBridgeEvent::PortForwardStarted {
            cluster_id: "prod".to_string(),
            port_forward: pf.clone(),
        },
    );
    assert!(started.is_some());
    assert!(modal.is_none());
    assert_eq!(pf_state.port_forwards, vec![pf.clone()]);
    let shown = &pf_state.port_forwards[0];
    assert_eq!(shown.kind, "Deployment");
    assert_eq!(shown.namespace, "default");
    assert_eq!(shown.local_port, 8080);
    assert_eq!(shown.remote_port, 80);
    assert!(toast.current().is_some());

    let _ = apply_port_forward_event(
        &mut pf_state,
        &mut modal,
        &mut toast,
        &ClusterBridgeEvent::PortForwardStopped {
            cluster_id: "prod".to_string(),
            id: pf.id,
        },
    );
    assert!(pf_state.port_forwards.is_empty());
}

#[test]
fn test_sidebar_utility_theme_cycle_persists_next_mode() {
    assert_eq!(ThemeMode::Dark.next(), ThemeMode::Light);
    assert_eq!(ThemeMode::Light.next(), ThemeMode::System);
    assert_eq!(ThemeMode::System.next(), ThemeMode::Dark);

    assert_eq!(theme_mode_tooltip(ThemeMode::Dark, true), "Theme: Dark");
    assert_eq!(theme_mode_tooltip(ThemeMode::Light, false), "Theme: Light");
    assert_eq!(
        theme_mode_tooltip(ThemeMode::System, true),
        "Theme: System (Dark)"
    );
}

#[test]
fn test_orbit_github_repo_url_is_valid_https() {
    assert_eq!(
        ORBIT_GITHUB_REPO_URL,
        "https://github.com/vantoan1511/orbit"
    );
}

#[test]
fn test_shell_drawer_escape_dismissal_closes_notifications_and_profile() {
    let mut drawer = ActiveShellDrawer::Notifications;
    assert!(drawer.close());
    assert_eq!(drawer, ActiveShellDrawer::None);
    assert!(!drawer.close());

    drawer.toggle(ActiveShellDrawer::UserProfile);
    assert_eq!(drawer, ActiveShellDrawer::UserProfile);
    assert!(drawer.close());
    assert_eq!(drawer, ActiveShellDrawer::None);
}

#[test]
fn test_notification_recorded_from_bridge_events() {
    let ok_event = ClusterBridgeEvent::WorkloadActionSucceeded {
        cluster_id: "prod".to_string(),
        action: WorkloadActionKind::Restart,
        kind: "Deployment".to_string(),
        namespace: "default".to_string(),
        name: "api".to_string(),
        message: "Restarted api".to_string(),
    };
    let (sev, title, msg) = notification_from_bridge_event(&ok_event).expect("should map");
    assert_eq!(sev, NotificationSeverity::Success);
    assert_eq!(title, "Deployment api");
    assert_eq!(msg, "Restarted api");

    let err_event = ClusterBridgeEvent::PortForwardFailed {
        cluster_id: "prod".to_string(),
        id: None,
        message: "Port in use".to_string(),
    };
    let (sev, title, msg) = notification_from_bridge_event(&err_event).expect("should map");
    assert_eq!(sev, NotificationSeverity::Error);
    assert_eq!(title, "Port Forward Failed");
    assert_eq!(msg, "Port in use");

    let noisy_event = ClusterBridgeEvent::PodsLoaded {
        cluster_id: "prod".to_string(),
        generation: 1,
        pods: Vec::new(),
    };
    assert!(notification_from_bridge_event(&noisy_event).is_none());
}

#[test]
fn test_table_container_width_accounts_for_sidebar_state() {
    let mut sidebar = SidebarLayoutState::new();
    sidebar.is_collapsed = false;
    sidebar.panel_width = 240.0;
    assert_eq!(
        table_container_width(1280.0, &sidebar),
        (1280.0 - ACTIVITY_BAR_WIDTH - 240.0).max(320.0)
    );

    sidebar.is_collapsed = true;
    assert_eq!(
        table_container_width(1280.0, &sidebar),
        (1280.0 - ACTIVITY_BAR_WIDTH).max(320.0)
    );
    assert_eq!(table_container_width(200.0, &sidebar), 320.0);

    let cols = vec![
        crate::components::TableColumn::new("name", "Name").flex_width(2.0, px(140.0)),
        crate::components::TableColumn::new("age", "Age").fixed_width(px(80.0)),
    ];
    let mut table = crate::components::DataTableState::new();
    table.column_widths.insert("name".to_string(), 1100.0);
    table.column_widths.insert("age".to_string(), 80.0);

    let container_width = table_container_width(800.0, &sidebar);
    assert!(table.clamp_column_widths_for_viewport(&cols, container_width));
    assert_eq!(
        table.column_widths.get("name").copied(),
        Some(crate::components::hydrated_column_max_width(
            140.0,
            container_width
        ))
    );
    assert_eq!(table.column_widths.get("age").copied(), Some(80.0));
}

#[test]
fn test_global_shortcut_guard_blocks_slash_and_r_when_text_input_active() {
    assert_eq!(
        resolve_global_workspace_shortcut("/", Some("/"), false, false, false, true),
        None
    );
    assert_eq!(
        resolve_global_workspace_shortcut("r", Some("r"), false, false, false, true),
        None
    );
    assert_eq!(
        resolve_global_workspace_shortcut("/", Some("/"), false, false, false, false),
        Some(GlobalWorkspaceShortcut::FocusSearch)
    );
    assert_eq!(
        resolve_global_workspace_shortcut("r", Some("r"), false, false, false, false),
        Some(GlobalWorkspaceShortcut::RefreshWorkspace)
    );
    assert_eq!(
        resolve_global_workspace_shortcut("k", Some("k"), true, false, false, true),
        Some(GlobalWorkspaceShortcut::ToggleCommandPalette)
    );
    assert_eq!(
        resolve_global_workspace_shortcut("k", Some("k"), false, true, false, true),
        Some(GlobalWorkspaceShortcut::ToggleCommandPalette)
    );
    assert_eq!(
        resolve_global_workspace_shortcut("b", Some("b"), true, false, false, false),
        Some(GlobalWorkspaceShortcut::ToggleSidebar)
    );
}

#[test]
fn test_global_workspace_shortcut_maps_ctrl_or_cmd_p_to_command_palette() {
    assert_eq!(
        resolve_global_workspace_shortcut("p", Some("p"), true, false, false, false),
        Some(GlobalWorkspaceShortcut::ToggleCommandPalette)
    );
    assert_eq!(
        resolve_global_workspace_shortcut("p", Some("p"), false, true, false, true),
        Some(GlobalWorkspaceShortcut::ToggleCommandPalette)
    );
    assert_eq!(
        resolve_global_workspace_shortcut("p", Some("p"), true, false, true, false),
        None
    );
    assert_eq!(
        resolve_global_workspace_shortcut("p", Some("p"), false, false, false, false),
        None
    );
}

#[test]
fn test_shortcut_hint_labels_adapt_to_platform() {
    assert_eq!(primary_shortcut_label_for_os("K", true), "⌘K");
    assert_eq!(primary_shortcut_label_for_os("K", false), "Ctrl+K");
    assert_eq!(primary_shortcut_label_for_os("B", true), "⌘B");
    assert_eq!(primary_shortcut_label_for_os("B", false), "Ctrl+B");
}

#[test]
fn drain_event_batch_caps_at_max_and_coalesces_burst() {
    use orbit_core::kubernetes::watchers::WatchUpdate;

    let (tx, mut rx) = mpsc::unbounded_channel();
    for _ in 0..500 {
        let _ = tx.send(ClusterBridgeEvent::ResourceWatchUpdated {
            cluster_id: "ctx-a".to_string(),
            generation: 1,
            payload: crate::state::ResourceWatchPayload::Pods(WatchUpdate::Delta(Vec::new())),
        });
    }

    let Some(first) = rx.try_recv().ok() else {
        panic!("expected queued event");
    };
    let batch = drain_ready_events(&mut rx, first, MAX_EVENTS_PER_FRAME_BATCH);
    assert_eq!(batch.len(), MAX_EVENTS_PER_FRAME_BATCH);

    let mut remaining = 0usize;
    while rx.try_recv().is_ok() {
        remaining += 1;
    }
    assert_eq!(remaining, 500 - MAX_EVENTS_PER_FRAME_BATCH);
}

#[test]
fn should_pace_after_batch_only_throttles_watch_bursts_not_user_actions() {
    let pure_watch = BatchApplySummary {
        should_notify: true,
        pure_watch_batch: true,
    };
    let wait = should_pace_after_batch(pure_watch, std::time::Duration::from_millis(4));
    assert_eq!(wait, Some(std::time::Duration::from_millis(12)));
    assert_eq!(
        should_pace_after_batch(pure_watch, FRAME_PACING_INTERVAL),
        None
    );

    let bg_watch = BatchApplySummary {
        should_notify: false,
        pure_watch_batch: true,
    };
    assert_eq!(
        should_pace_after_batch(bg_watch, std::time::Duration::from_millis(1)),
        None
    );

    let user_action = BatchApplySummary {
        should_notify: true,
        pure_watch_batch: false,
    };
    assert_eq!(
        should_pace_after_batch(user_action, std::time::Duration::from_millis(1)),
        None
    );
}

#[test]
fn burst_stress_10000_pod_updates_stays_fast_and_bounded() {
    use orbit_core::kubernetes::models::PodInfo;
    use orbit_core::kubernetes::watchers::{
        TypedEmitDedup, TypedWatchBuffer, WatchAction, WatchItem, WatchUpdate,
    };

    let start = std::time::Instant::now();
    let mut dedup = TypedEmitDedup::new();
    let mut buffer = TypedWatchBuffer::<PodInfo>::new();
    let mut pods_state = crate::state::PodsState::default();
    let _ = pods_state.begin_load_for_cluster("ctx-a");
    pods_state.watch_generation = 1;
    pods_state.table.sort = Some(crate::components::data_table::SortState {
        column_id: "status".to_string(),
        direction: crate::components::data_table::SortDirection::Asc,
    });
    let ns = NamespaceFilterState::default();

    const UNIQUE_PODS: usize = 500;
    for i in 0..10_000usize {
        let pod_idx = i % UNIQUE_PODS;
        let name = format!("pod-{pod_idx:04}");
        let key = format!("prod/{name}");
        let status = if i % 3 == 0 { "Running" } else { "Pending" };
        let pod = PodInfo {
            name,
            namespace: "prod".to_string(),
            status: status.to_string(),
            age: "1m".to_string(),
            cpu: None,
            memory: None,
            cpu_cores: None,
            memory_bytes: None,
            cpu_pct: None,
            memory_pct: None,
            node: Some("node-1".to_string()),
            restarts: (i / UNIQUE_PODS) as i32,
            images: Vec::new(),
            labels: Default::default(),
            annotations: Default::default(),
            ip: None,
            node_ip: None,
            controlled_by: None,
            qos_class: None,
            containers: Vec::new(),
        };

        if dedup.should_emit(&key, WatchAction::Applied, &pod)
            && buffer.upsert(WatchItem {
                key,
                action: WatchAction::Applied,
                item: pod,
            })
            && let Some(batch) = buffer.take_batch()
        {
            let _ = pods_state.apply_pod_watch_update("ctx-a", 1, WatchUpdate::Delta(batch));
        }
    }
    if let Some(batch) = buffer.take_batch() {
        let _ = pods_state.apply_pod_watch_update("ctx-a", 1, WatchUpdate::Delta(batch));
    }

    let rows_a = views::pods::cached_filtered_pods(&pods_state, &ns);
    let rows_b = views::pods::cached_filtered_pods(&pods_state, &ns);
    assert!(std::rc::Rc::ptr_eq(&rows_a, &rows_b));
    assert_eq!(pods_state.pods.len(), UNIQUE_PODS);
    assert_eq!(pods_state.key_index.len(), UNIQUE_PODS);
    assert_eq!(rows_a.len(), UNIQUE_PODS);
    // Debug builds run 800+ tests concurrently on shared CPU, so keep the strict
    // 500ms budget for release builds while still catching O(n^2) regressions in debug.
    const MAX_BURST_MS: u64 = if cfg!(debug_assertions) { 2_500 } else { 500 };
    assert!(
        start.elapsed() < std::time::Duration::from_millis(MAX_BURST_MS),
        "10,000 pod burst took {:?}, exceeding {}ms budget",
        start.elapsed(),
        MAX_BURST_MS
    );
}

#[gpui::test]
fn test_shell_titlebar_interactive_controls_do_not_block_empty_drag_or_lose_clicks(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::test::TestWindowExt as _;

    let config = OrbitConfig::default();
    let initial_theme = OrbitTheme::from_config(&config, WindowAppearance::Dark);
    let options = OrbitShell::window_options_for_theme(
        gpui::Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            gpui::size(px(1280.0), px(800.0)),
        ),
        &initial_theme,
    );
    let config_for_window = config.clone();

    let opened = cx.update(|cx| {
        gpui::init(cx);
        orbit_ui::init(cx);
        gpui::open_window(options, cx, move |window, cx| {
            let resolved_theme = OrbitTheme::from_config(&config_for_window, window.appearance());
            apply_theme(resolved_theme, window, cx);
            cx.new(|cx| OrbitShell::new_for_test(&config_for_window, window, cx))
        })
    });
    let Ok((window, view)) = opened else {
        panic!("failed to open OrbitShell test window");
    };

    cx.update(|cx| {
        view.update(cx, |shell, cx| {
            shell.state.clusters = vec![ClusterInfo {
                id: "test-ctx".to_string(),
                name: "test-ctx".to_string(),
                status: "connected".to_string(),
                alias: None,
                tags: Vec::new(),
                color: None,
                description: None,
                server_url: Some("https://127.0.0.1:6443".to_string()),
                safe_mode: false,
            }];
            shell.state.active_cluster_id = Some("test-ctx".to_string());
            shell.state.connection_state = ClusterConnectionState::Connected {
                cluster_id: "test-ctx".to_string(),
                display_name: "test-ctx".to_string(),
                k8s_version: Some("v1.31.0".to_string()),
            };
            shell.tabs.activate_cluster("test-ctx");
            shell.select_workspace_view(WorkspaceView::Pods, cx);
            cx.notify();
        });
    });

    let dispatch_mouse = |window: &mut Window,
                          cx: &mut gpui::App,
                          pos: gpui::Point<gpui::Pixels>,
                          click_count: usize| {
        let down = window.dispatch_event(
            gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
                position: pos,
                button: gpui::MouseButton::Left,
                modifiers: gpui::Modifiers::default(),
                click_count,
                first_mouse: false,
            }),
            cx,
        );
        let up = window.dispatch_event(
            gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
                position: pos,
                button: gpui::MouseButton::Left,
                modifiers: gpui::Modifiers::default(),
                click_count,
            }),
            cx,
        );
        (down, up)
    };

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            window.render_frame(cx);

            assert!(window.try_find("cluster-switcher-btn").is_none());
            assert!(window.try_find("refresh-clusters-btn").is_none());
            assert!(window.try_find("switch-to-old-ui").is_none());
            assert!(window.try_find("orbit-titlebar-left-slot").is_some());
            assert!(window.try_find("titlebar-sidebar-toggle-btn").is_some());
            assert!(window.try_find("orbit-titlebar-right-slot").is_none());
            assert!(
                window
                    .try_find(namespace_selector_btn_id(
                        &WorkspaceTab::View(WorkspaceView::Pods).tab_id()
                    ))
                    .is_some()
            );
            assert!(window.try_find("command-palette-trigger-btn").is_some());

            // Verify close button sits flush with top-right viewport edge even when unmaximized.
            let layout = components::resolve_titlebar_layout_spec(
                components::TitlebarPlatform::current(),
                window.window_decorations(),
            );
            if layout.show_window_controls {
                let close_bounds = window.find("orbit-titlebar-close").bounds();
                assert_eq!(close_bounds.top(), px(0.0));
                assert_eq!(close_bounds.right(), window.viewport_size().width);
            }
        });
    });

    // 0. Clicking titlebar-sidebar-toggle-btn toggles sidebar collapse without dragging.
    cx.update(|cx| {
        assert!(!view.read(cx).sidebar.is_collapsed);
        let _ = window.update(cx, |_, window, cx| {
            window.render_frame(cx);
            let toggle_center = window.find("titlebar-sidebar-toggle-btn").bounds().center();
            let (down, _) = dispatch_mouse(window, cx, toggle_center, 1);
            assert!(!down.propagate);
            assert!(down.default_prevented);
        });
    });
    cx.update(|cx| {
        assert!(view.read(cx).sidebar.is_collapsed);
        view.update(cx, |shell, cx| {
            shell.sidebar.toggle_collapse();
            cx.notify();
        });
    });

    // 1. Clicking namespace-selector-btn opens namespace dropdown.
    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            window.render_frame(cx);
            let ns_center = window
                .find(namespace_selector_btn_id(&WorkspaceTab::View(WorkspaceView::Pods).tab_id()))
                .bounds()
                .center();
            let (down, _) = dispatch_mouse(window, cx, ns_center, 1);
            assert!(!down.propagate);
            assert!(down.default_prevented);
        });
    });
    cx.update(|cx| {
        assert!(view.read(cx).resources.namespaces.is_dropdown_open_for(&WorkspaceTab::View(WorkspaceView::Pods).tab_id()));
        // Close dropdown before next click.
        view.update(cx, |shell, cx| {
            shell.resources.namespaces.close_all_dropdowns();
            cx.notify();
        });
    });

    // 2. Clicking command-palette-trigger-btn opens command palette.
    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            window.render_frame(cx);
            let palette_center = window.find("command-palette-trigger-btn").bounds().center();
            let (down, _) = dispatch_mouse(window, cx, palette_center, 1);
            assert!(!down.propagate);
            assert!(down.default_prevented);
        });
    });
    cx.update(|cx| {
        assert!(view.read(cx).command_palette.is_open);
        view.update(cx, |shell, cx| {
            shell.command_palette.close();
            cx.notify();
        });
    });

    // 3. Empty space in left and right drag regions leaves menus closed & propagates on Windows.
    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            window.render_frame(cx);
            let drag_left = window.find("orbit-titlebar-drag-region-left").bounds().center();
            let drag_right = window.find("orbit-titlebar-drag-region").bounds().center();

            for pos in [drag_left, drag_right] {
                let (down_1, _) = dispatch_mouse(window, cx, pos, 1);
                let (down_2, _) = dispatch_mouse(window, cx, pos, 2);
                if components::TitlebarPlatform::current() == components::TitlebarPlatform::Windows
                {
                    assert!(down_1.propagate);
                    assert!(down_2.propagate);
                }
            }
        });
    });
    cx.update(|cx| {
        let shell = view.read(cx);
        assert!(!shell.state.dropdown_open);
        assert!(!shell.resources.namespaces.is_dropdown_open());
        assert!(!shell.command_palette.is_open);
    });
}

#[gpui::test]
fn test_table_event_column_widths_changed_updates_and_persists_config(
    cx: &mut gpui::TestAppContext,
) {
    let config = OrbitConfig::default();
    let initial_theme = OrbitTheme::from_config(&config, WindowAppearance::Dark);
    let options = OrbitShell::window_options_for_theme(
        gpui::Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            gpui::size(px(1280.0), px(800.0)),
        ),
        &initial_theme,
    );
    let config_for_window = config.clone();

    let opened = cx.update(|cx| {
        gpui::init(cx);
        orbit_ui::init(cx);
        gpui::open_window(options, cx, move |window, cx| {
            let resolved_theme = OrbitTheme::from_config(&config_for_window, window.appearance());
            apply_theme(resolved_theme, window, cx);
            cx.new(|cx| OrbitShell::new_for_test(&config_for_window, window, cx))
        })
    });
    let Ok((window, view)) = opened else {
        panic!("failed to open OrbitShell test window");
    };

    let table_entity = cx
        .update(|cx| {
            window.update(cx, |_, window, cx| {
                view.update(cx, |shell, cx| {
                    shell.ensure_kit_table_for_view(
                        WorkspaceView::Pods,
                        &initial_theme,
                        window,
                        cx,
                    );
                    shell.resources.pods.table.kit_table.clone()
                })
            })
        })
        .expect("window update should succeed")
        .expect("pods kit_table should be created");

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            let cols = views::pods::pod_columns();
            table_entity.update(cx, |table, cx| {
                let kit_cols = cols
                    .iter()
                    .map(|c| {
                        crate::components::data_table::to_kit_column(
                            c,
                            &crate::components::DataTableState::new(),
                        )
                    })
                    .collect();
                table.delegate_mut().sync_from(
                    cols,
                    0,
                    0,
                    std::rc::Rc::new(|_| String::new()),
                    std::rc::Rc::new(|_, _, _| div().into_any_element()),
                    None,
                    None,
                    kit_cols,
                    initial_theme.clone(),
                );
                cx.emit(gpui::component::table::TableEvent::ColumnWidthsChanged(
                    vec![px(240.0), px(110.0)],
                ));
            });
            let _ = window;
        });
    });

    cx.run_until_parked();

    cx.update(|cx| {
        let shell = view.read(cx);
        assert_eq!(
            shell.resources.pods.table.column_widths.get("name"),
            Some(&240.0)
        );
        assert_eq!(
            shell
                .table_preferences
                .tables
                .get("pods")
                .and_then(|c| c.column_widths.get("name"))
                .copied(),
            Some(240)
        );
    });
}

#[gpui::test]
fn test_table_event_select_row_selects_without_opening_drawer_and_double_click_opens_drawer(
    cx: &mut gpui::TestAppContext,
) {
    let config = OrbitConfig::default();
    let initial_theme = OrbitTheme::from_config(&config, WindowAppearance::Dark);
    let options = OrbitShell::window_options_for_theme(
        gpui::Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            gpui::size(px(1280.0), px(800.0)),
        ),
        &initial_theme,
    );
    let config_for_window = config.clone();

    let opened = cx.update(|cx| {
        gpui::init(cx);
        orbit_ui::init(cx);
        gpui::open_window(options, cx, move |window, cx| {
            let resolved_theme = OrbitTheme::from_config(&config_for_window, window.appearance());
            apply_theme(resolved_theme, window, cx);
            cx.new(|cx| OrbitShell::new_for_test(&config_for_window, window, cx))
        })
    });
    let Ok((window, view)) = opened else {
        panic!("failed to open OrbitShell test window");
    };

    let table_entity = cx
        .update(|cx| {
            window.update(cx, |_, window, cx| {
                view.update(cx, |shell, cx| {
                    shell.ensure_kit_table_for_view(
                        WorkspaceView::Pods,
                        &initial_theme,
                        window,
                        cx,
                    );
                    shell.resources.pods.table.kit_table.clone()
                })
            })
        })
        .expect("window update should succeed")
        .expect("pods kit_table should be created");

    let shell_entity = view.clone();
    cx.update(|cx| {
        let _ = window.update(cx, |_, _, cx| {
            let cols = views::pods::pod_columns();
            table_entity.update(cx, |table, _cx| {
                let kit_cols = cols
                    .iter()
                    .map(|c| {
                        crate::components::data_table::to_kit_column(
                            c,
                            &crate::components::DataTableState::new(),
                        )
                    })
                    .collect();
                let delegate = table.delegate_mut();
                delegate.sync_from(
                    cols,
                    1,
                    0,
                    std::rc::Rc::new(|_| "default/nginx-abc".to_string()),
                    std::rc::Rc::new(|_, _, _| div().into_any_element()),
                    None,
                    None,
                    kit_cols,
                    initial_theme.clone(),
                );
                let target_shell = shell_entity.clone();
                delegate.on_row_click = Some(std::rc::Rc::new(
                    move |_row_idx, row_key, _event, _window, cx| {
                        target_shell.update(cx, |shell, cx| {
                            shell.resources.pods.table.selected_row_key = Some(row_key.to_string());
                            if let Some((ns, name)) = row_key.as_ref().split_once('/') {
                                shell.open_resource_drawer(
                                    ResourceDrawerTarget::Pod {
                                        name: name.to_string(),
                                        namespace: ns.to_string(),
                                    },
                                    ResourceDrawerTabId::Overview,
                                    cx,
                                );
                            }
                        });
                    },
                ));
            });
            table_entity.update(cx, |_, cx| {
                cx.emit(gpui::component::table::TableEvent::SelectRow(0));
            });
        });
    });

    cx.run_until_parked();

    cx.update(|cx| {
        let shell = view.read(cx);
        assert_eq!(
            shell.resources.pods.table.selected_row_key.as_deref(),
            Some("default/nginx-abc")
        );
        assert!(!shell.drawer.is_open);
    });

    cx.update(|cx| {
        let _ = window.update(cx, |_, _, cx| {
            table_entity.update(cx, |_, cx| {
                cx.emit(gpui::component::table::TableEvent::DoubleClickedRow(0));
            });
        });
    });

    cx.run_until_parked();

    cx.update(|cx| {
        let shell = view.read(cx);
        assert_eq!(
            shell.resources.pods.table.selected_row_key.as_deref(),
            Some("default/nginx-abc")
        );
        assert!(shell.drawer.is_open);
    });
}

#[test]
fn test_gpui_kit_assets_provides_table_sort_icons() {
    use gpui::AssetSource as _;
    use gpui::component::{IconName, IconNamed as _};

    let assets = gpui::assets::Assets;
    for icon in [
        IconName::ChevronsUpDown,
        IconName::SortAscending,
        IconName::SortDescending,
    ] {
        let path = icon.path();
        let bytes = assets
            .load(path.as_ref())
            .expect("asset load should not error")
            .expect("table sort icon SVG should exist in gpui::assets::Assets");
        assert!(!bytes.is_empty());
    }
}

#[gpui::test]
fn test_shell_open_context_menu_blocks_background_clicks_scroll_and_preserves_drawer(
    cx: &mut gpui::TestAppContext,
) {
    use crate::components::{ContextMenuItem, ResourceDrawerTabId};

    let config = OrbitConfig::default();
    let initial_theme = OrbitTheme::from_config(&config, WindowAppearance::Dark);
    let options = OrbitShell::window_options_for_theme(
        gpui::Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            gpui::size(px(1280.0), px(800.0)),
        ),
        &initial_theme,
    );
    let config_for_window = config.clone();

    let (window, view) = cx
        .update(|cx| {
            gpui::init(cx);
            gpui::open_window(options, cx, move |window, cx| {
                let resolved_theme =
                    OrbitTheme::from_config(&config_for_window, window.appearance());
                apply_theme(resolved_theme, window, cx);
                cx.new(|cx| OrbitShell::new_for_test(&config_for_window, window, cx))
            })
        })
        .expect("failed to open OrbitShell test window");

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                view.update(cx, |shell, cx| {
                    let _ = shell.drawer.open_or_switch(
                        Some("test-ctx"),
                        ResourceDrawerTarget::Deployment {
                            name: "api".to_string(),
                            namespace: "default".to_string(),
                        },
                        ResourceDrawerTabId::Overview,
                    );
                    shell.open_context_menu(
                        gpui::point(px(120.0), px(120.0)),
                        vec![ContextMenuEntry::Item(ContextMenuItem::new(
                            "inspect", "Inspect",
                        ))],
                        window,
                        cx,
                    );
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();

    let outside_point = gpui::point(px(700.0), px(20.0));
    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                let move_res = window.dispatch_event(
                    gpui::PlatformInput::MouseMove(MouseMoveEvent {
                        position: outside_point,
                        pressed_button: None,
                        modifiers: gpui::Modifiers::default(),
                    }),
                    cx,
                );
                assert!(!move_res.propagate);

                let scroll_res = window.dispatch_event(
                    gpui::PlatformInput::Scroll(gpui::ScrollEvent {
                        position: outside_point,
                        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.0), px(-80.0))),
                        modifiers: gpui::Modifiers::default(),
                        touch_phase: gpui::TouchPhase::Moved,
                        source: gpui::ScrollSource::default(),
                    }),
                    cx,
                );
                assert!(!scroll_res.propagate);

                let left_down = window.dispatch_event(
                    gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
                        position: outside_point,
                        button: MouseButton::Left,
                        modifiers: gpui::Modifiers::default(),
                        click_count: 1,
                        first_mouse: false,
                    }),
                    cx,
                );
                assert!(!left_down.propagate);
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        let shell = view.read(cx);
        assert!(!shell.context_menu.is_open);
        assert!(shell.drawer.is_open);
        assert!(!shell.state.dropdown_open);
        assert!(!shell.resources.namespaces.is_dropdown_open());
    });

    // Re-open context menu and verify Right-click outside dismisses without closing drawer
    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                view.update(cx, |shell, cx| {
                    shell.open_context_menu(
                        gpui::point(px(120.0), px(120.0)),
                        vec![ContextMenuEntry::Item(ContextMenuItem::new(
                            "inspect", "Inspect",
                        ))],
                        window,
                        cx,
                    );
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                let right_down = window.dispatch_event(
                    gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
                        position: outside_point,
                        button: MouseButton::Right,
                        modifiers: gpui::Modifiers::default(),
                        click_count: 1,
                        first_mouse: false,
                    }),
                    cx,
                );
                assert!(!right_down.propagate);
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        let shell = view.read(cx);
        assert!(!shell.context_menu.is_open);
        assert!(shell.drawer.is_open);
    });
}

#[test]
fn test_cluster_added_initializes_port_forwards_and_preserves_started_deployment() {
    use orbit_core::kubernetes::manager::ClusterSwitchOutcome;
    use orbit_core::kubernetes::models::UserProfileInfo;

    let mut pf_state = PortForwardsState::default();
    let mut modal = None;
    let mut toast = ActionToastState::default();

    let added_event = ClusterBridgeEvent::ClusterAdded {
        added_contexts: vec!["prod".to_string()],
        switch_outcome: Some(ClusterSwitchOutcome {
            context_name: "prod".to_string(),
            healthy: true,
            k8s_version: Some("v1.31.0".to_string()),
            error_message: None,
        }),
        clusters: vec![],
        profile: Some(UserProfileInfo {
            active_context: Some("prod".to_string()),
            cluster_name: Some("prod".to_string()),
            server_url: Some("https://k8s.example.com".to_string()),
            user_name: Some("admin".to_string()),
            auth_type: "client-certificate".to_string(),
            kubeconfig_paths: vec![],
            k8s_version: Some("v1.31.0".to_string()),
        }),
    };

    let (cmds, _) = apply_port_forward_event(&mut pf_state, &mut modal, &mut toast, &added_event)
        .expect("ClusterAdded with healthy switch_outcome should initialize port_forwards");
    assert_eq!(
        cmds,
        vec![ClusterBridgeCommand::LoadPortForwards {
            cluster_id: "prod".to_string(),
            generation: 1,
        }]
    );

    let pf = orbit_core::kubernetes::port_forward::PersistedPortForward {
        id: "default/Deployment/api:8080:80".to_string(),
        cluster_id: "prod".to_string(),
        namespace: "default".to_string(),
        kind: "Deployment".to_string(),
        name: "api".to_string(),
        local_port: 8080,
        remote_port: 80,
    };

    let (_, toast_info) = apply_port_forward_event(
        &mut pf_state,
        &mut modal,
        &mut toast,
        &ClusterBridgeEvent::PortForwardStarted {
            cluster_id: "prod".to_string(),
            port_forward: pf.clone(),
        },
    )
    .expect("PortForwardStarted should be handled");
    assert!(toast_info.is_some());
    assert_eq!(pf_state.port_forwards, vec![pf]);
}

#[test]
fn test_load_command_for_active_view_includes_port_forward() {
    use orbit_core::kubernetes::manager::ClusterSwitchOutcome;
    use orbit_core::kubernetes::models::UserProfileInfo;

    let mut state = ClusterSwitcherState::default();
    let mut resources = WorkspaceResourcesState::default();
    state.apply_event(ClusterBridgeEvent::ClusterConnected {
        generation: 0,
        outcome: ClusterSwitchOutcome {
            context_name: "prod".to_string(),
            healthy: true,
            k8s_version: Some("v1.31.0".to_string()),
            error_message: None,
        },
        clusters: vec![],
        profile: UserProfileInfo {
            active_context: Some("prod".to_string()),
            cluster_name: Some("prod".to_string()),
            server_url: Some("https://k8s.example.com".to_string()),
            user_name: Some("admin".to_string()),
            auth_type: "client-certificate".to_string(),
            kubeconfig_paths: vec![],
            k8s_version: Some("v1.31.0".to_string()),
        },
        reused_connection: false,
        evicted_cluster_id: None,
    });
    resources.port_forwards.reset_for_cluster("prod");

    let cmd =
        load_command_for_active_view(&state, &mut resources, Some(WorkspaceView::PortForward));
    assert_eq!(
        cmd,
        Some(ClusterBridgeCommand::LoadPortForwards {
            cluster_id: "prod".to_string(),
            generation: 2,
        })
    );
}

#[gpui::test]
fn test_port_forward_view_renders_deployment_tunnel_with_nonzero_table_height(
    cx: &mut gpui::TestAppContext,
) {
    use orbit_core::kubernetes::manager::ClusterSwitchOutcome;
    use orbit_core::kubernetes::models::UserProfileInfo;

    let config = OrbitConfig::default();
    let initial_theme = OrbitTheme::from_config(&config, WindowAppearance::Dark);
    let options = OrbitShell::window_options_for_theme(
        gpui::Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            gpui::size(px(1280.0), px(800.0)),
        ),
        &initial_theme,
    );
    let config_for_window = config.clone();

    let opened = cx.update(|cx| {
        gpui::init(cx);
        orbit_ui::init(cx);
        gpui::open_window(options, cx, move |window, cx| {
            let resolved_theme = OrbitTheme::from_config(&config_for_window, window.appearance());
            apply_theme(resolved_theme, window, cx);
            cx.new(|cx| OrbitShell::new_for_test(&config_for_window, window, cx))
        })
    });
    let Ok((window, view)) = opened else {
        panic!("failed to open OrbitShell test window");
    };

    let pf = orbit_core::kubernetes::port_forward::PersistedPortForward {
        id: "default/Deployment/api:8080:80".to_string(),
        cluster_id: "prod".to_string(),
        namespace: "default".to_string(),
        kind: "Deployment".to_string(),
        name: "api".to_string(),
        local_port: 8080,
        remote_port: 80,
    };

    cx.update(|cx| {
        window
            .update(cx, |_, _window, cx| {
                view.update(cx, |shell, cx| {
                    let connect = ClusterBridgeEvent::ClusterConnected {
                        generation: 0,
                        outcome: ClusterSwitchOutcome {
                            context_name: "prod".to_string(),
                            healthy: true,
                            k8s_version: Some("v1.31.0".to_string()),
                            error_message: None,
                        },
                        clusters: vec![],
                        profile: UserProfileInfo {
                            active_context: Some("prod".to_string()),
                            cluster_name: Some("prod".to_string()),
                            server_url: Some("https://k8s.example.com".to_string()),
                            user_name: Some("admin".to_string()),
                            auth_type: "client-certificate".to_string(),
                            kubeconfig_paths: vec![],
                            k8s_version: Some("v1.31.0".to_string()),
                        },
                        reused_connection: false,
                        evicted_cluster_id: None,
                    };
                    let _ = apply_port_forward_event(
                        &mut shell.resources.port_forwards,
                        &mut shell.port_forward_modal,
                        &mut shell.action_toast,
                        &connect,
                    );
                    let _ = apply_cluster_event_with_tabs(
                        &mut shell.state,
                        &mut shell.sidebar,
                        &mut shell.resources,
                        &mut shell.tabs,
                        connect,
                    );
                    // Visit PortForward while empty first, then switch to Deployments
                    shell.select_workspace_view(WorkspaceView::PortForward, cx);
                });
            })
            .expect("window update");
    });

    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, _window, cx| {
                view.update(cx, |shell, cx| {
                    shell.select_workspace_view(WorkspaceView::Deployments, cx);
                    let _ = apply_port_forward_event(
                        &mut shell.resources.port_forwards,
                        &mut shell.port_forward_modal,
                        &mut shell.action_toast,
                        &ClusterBridgeEvent::PortForwardStarted {
                            cluster_id: "prod".to_string(),
                            port_forward: pf.clone(),
                        },
                    );
                    // Simulate stale empty PortForwardsLoaded arriving after Started
                    let _ = apply_port_forward_event(
                        &mut shell.resources.port_forwards,
                        &mut shell.port_forward_modal,
                        &mut shell.action_toast,
                        &ClusterBridgeEvent::PortForwardsLoaded {
                            cluster_id: "prod".to_string(),
                            generation: 1,
                            port_forwards: Vec::new(),
                        },
                    );
                    shell.select_workspace_view(WorkspaceView::PortForward, cx);
                });
            })
            .expect("window update");
    });

    cx.run_until_parked();

    let (rows_count, cols_count, first_row_key, body_height) = cx.update(|cx| {
        let shell = view.read(cx);
        let kit_table = shell
            .resources
            .port_forwards
            .table
            .kit_table
            .clone()
            .expect("port_forwards kit_table should be initialized");
        let table = kit_table.read(cx);
        let rows = table.delegate().row_count;
        let cols = table.delegate().kit_columns.len();
        let key = table.delegate().row_key_at(0).map(|(_, k)| k.to_string());
        let height = table
            .vertical_scroll_handle
            .0
            .borrow()
            .base_handle
            .bounds()
            .size
            .height;
        (rows, cols, key, height)
    });

    assert_eq!(rows_count, 1);
    assert_eq!(cols_count, 8);
    assert_eq!(
        first_row_key.as_deref(),
        Some("default/Deployment/api:8080:80")
    );
    assert!(
        body_height > px(60.0),
        "Port Forward DataTable body collapsed to height {body_height:?} — rows would be invisible!"
    );

    // Mutate row state without changing row_count and verify render converges cleanly
    cx.update(|cx| {
        window
            .update(cx, |_, _window, cx| {
                view.update(cx, |shell, cx| {
                    shell.resources.port_forwards.mark_stopping(&pf.id);
                    cx.notify();
                });
            })
            .expect("window update");
    });

    cx.run_until_parked();
}

#[gpui::test]
fn test_port_forward_selection_column_toggles_rows_and_header_state_without_row_navigation(
    cx: &mut gpui::TestAppContext,
) {
    use orbit_core::kubernetes::manager::ClusterSwitchOutcome;
    use orbit_core::kubernetes::models::UserProfileInfo;

    let config = OrbitConfig::default();
    let initial_theme = OrbitTheme::from_config(&config, WindowAppearance::Dark);
    let options = OrbitShell::window_options_for_theme(
        gpui::Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            gpui::size(px(1280.0), px(800.0)),
        ),
        &initial_theme,
    );
    let config_for_window = config.clone();

    let opened = cx.update(|cx| {
        gpui::init(cx);
        orbit_ui::init(cx);
        gpui::open_window(options, cx, move |window, cx| {
            let resolved_theme = OrbitTheme::from_config(&config_for_window, window.appearance());
            apply_theme(resolved_theme, window, cx);
            cx.new(|cx| OrbitShell::new_for_test(&config_for_window, window, cx))
        })
    });
    let Ok((window, view)) = opened else {
        panic!("failed to open OrbitShell test window");
    };

    let pf1 = orbit_core::kubernetes::port_forward::PersistedPortForward {
        id: "default/Deployment/api:8080:80".to_string(),
        cluster_id: "prod".to_string(),
        namespace: "default".to_string(),
        kind: "Deployment".to_string(),
        name: "api".to_string(),
        local_port: 8080,
        remote_port: 80,
    };
    let pf2 = orbit_core::kubernetes::port_forward::PersistedPortForward {
        id: "default/Service/web:3000:3000".to_string(),
        cluster_id: "prod".to_string(),
        namespace: "default".to_string(),
        kind: "Service".to_string(),
        name: "web".to_string(),
        local_port: 3000,
        remote_port: 3000,
    };

    cx.update(|cx| {
        window
            .update(cx, |_, _window, cx| {
                view.update(cx, |shell, cx| {
                    let connect = ClusterBridgeEvent::ClusterConnected {
                        generation: 0,
                        outcome: ClusterSwitchOutcome {
                            context_name: "prod".to_string(),
                            healthy: true,
                            k8s_version: Some("v1.31.0".to_string()),
                            error_message: None,
                        },
                        clusters: vec![],
                        profile: UserProfileInfo {
                            active_context: Some("prod".to_string()),
                            cluster_name: Some("prod".to_string()),
                            server_url: Some("https://k8s.example.com".to_string()),
                            user_name: Some("admin".to_string()),
                            auth_type: "client-certificate".to_string(),
                            kubeconfig_paths: vec![],
                            k8s_version: Some("v1.31.0".to_string()),
                        },
                        reused_connection: false,
                        evicted_cluster_id: None,
                    };
                    let _ = apply_port_forward_event(
                        &mut shell.resources.port_forwards,
                        &mut shell.port_forward_modal,
                        &mut shell.action_toast,
                        &connect,
                    );
                    let _ = apply_cluster_event_with_tabs(
                        &mut shell.state,
                        &mut shell.sidebar,
                        &mut shell.resources,
                        &mut shell.tabs,
                        connect,
                    );
                    let _ = apply_port_forward_event(
                        &mut shell.resources.port_forwards,
                        &mut shell.port_forward_modal,
                        &mut shell.action_toast,
                        &ClusterBridgeEvent::PortForwardsLoaded {
                            cluster_id: "prod".to_string(),
                            generation: 1,
                            port_forwards: vec![pf1.clone(), pf2.clone()],
                        },
                    );
                    shell.select_workspace_view(WorkspaceView::PortForward, cx);
                });
            })
            .expect("window update");
    });

    cx.run_until_parked();

    let (cols_count, lead_key, lead_selectable, lead_resizable, lead_movable, initial_header_state) =
        cx.update(|cx| {
            let shell = view.read(cx);
            let kit_table = shell
                .resources
                .port_forwards
                .table
                .kit_table
                .clone()
                .expect("port_forwards kit_table should be initialized");
            let table = kit_table.read(cx);
            let delegate = table.delegate();
            let lead = &delegate.kit_columns[0];
            (
                delegate.kit_columns.len(),
                lead.key.to_string(),
                lead.selectable,
                lead.resizable,
                lead.movable,
                delegate.header_selection_state(),
            )
        });

    assert_eq!(cols_count, 8);
    assert_eq!(lead_key, components::SELECTION_COLUMN_ID);
    assert!(!lead_selectable);
    assert!(!lead_resizable);
    assert!(!lead_movable);
    assert_eq!(
        initial_header_state,
        components::SelectionHeaderState::Unchecked
    );

    // Toggle row 0 via delegate callback: should select pf1 without changing selected_row_key or opening drawer
    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                let on_toggle_row = {
                    let shell = view.read(cx);
                    let kit_table = shell
                        .resources
                        .port_forwards
                        .table
                        .kit_table
                        .clone()
                        .expect("kit_table");
                    kit_table
                        .read(cx)
                        .delegate()
                        .on_toggle_row_select
                        .clone()
                        .expect("on_toggle_row_select callback")
                };
                on_toggle_row(0, SharedString::from(pf1.id.clone()), true, window, cx);
            })
            .expect("window update");
    });

    cx.run_until_parked();

    let (selected_ids_after_row, selected_row_key, drawer_open, indeterminate_state) =
        cx.update(|cx| {
            let shell = view.read(cx);
            let kit_table = shell
                .resources
                .port_forwards
                .table
                .kit_table
                .clone()
                .expect("kit_table");
            (
                shell.resources.port_forwards.selected_ids.clone(),
                shell.resources.port_forwards.table.selected_row_key.clone(),
                shell.drawer.is_open,
                kit_table.read(cx).delegate().header_selection_state(),
            )
        });

    assert_eq!(selected_ids_after_row.len(), 1);
    assert!(selected_ids_after_row.contains(&pf1.id));
    assert!(selected_row_key.is_none());
    assert!(!drawer_open);
    assert_eq!(
        indeterminate_state,
        components::SelectionHeaderState::Indeterminate
    );

    // Toggle header select-all -> Checked
    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                let on_toggle_all = {
                    let shell = view.read(cx);
                    let kit_table = shell
                        .resources
                        .port_forwards
                        .table
                        .kit_table
                        .clone()
                        .expect("kit_table");
                    kit_table
                        .read(cx)
                        .delegate()
                        .on_toggle_select_all
                        .clone()
                        .expect("on_toggle_select_all callback")
                };
                on_toggle_all(true, window, cx);
            })
            .expect("window update");
    });

    cx.run_until_parked();

    let (selected_count_all, checked_state) = cx.update(|cx| {
        let shell = view.read(cx);
        let kit_table = shell
            .resources
            .port_forwards
            .table
            .kit_table
            .clone()
            .expect("kit_table");
        (
            shell.resources.port_forwards.selected_ids.len(),
            kit_table.read(cx).delegate().header_selection_state(),
        )
    });
    assert_eq!(selected_count_all, 2);
    assert_eq!(checked_state, components::SelectionHeaderState::Checked);

    // Toggle header select-all again -> Unchecked
    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                let on_toggle_all = {
                    let shell = view.read(cx);
                    let kit_table = shell
                        .resources
                        .port_forwards
                        .table
                        .kit_table
                        .clone()
                        .expect("kit_table");
                    kit_table
                        .read(cx)
                        .delegate()
                        .on_toggle_select_all
                        .clone()
                        .expect("on_toggle_select_all callback")
                };
                on_toggle_all(false, window, cx);
            })
            .expect("window update");
    });

    cx.run_until_parked();

    let (selected_count_cleared, cleared_state) = cx.update(|cx| {
        let shell = view.read(cx);
        let kit_table = shell
            .resources
            .port_forwards
            .table
            .kit_table
            .clone()
            .expect("kit_table");
        (
            shell.resources.port_forwards.selected_ids.len(),
            kit_table.read(cx).delegate().header_selection_state(),
        )
    });
    assert_eq!(selected_count_cleared, 0);
    assert_eq!(cleared_state, components::SelectionHeaderState::Unchecked);
}

#[gpui::test]
fn test_kit_table_column_resize_release_persists_once_and_allows_immediate_sort_and_row_select(
    cx: &mut gpui::TestAppContext,
) {
    let config = OrbitConfig::default();
    let initial_theme = OrbitTheme::from_config(&config, WindowAppearance::Dark);
    let options = OrbitShell::window_options_for_theme(
        gpui::Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            gpui::size(px(1280.0), px(800.0)),
        ),
        &initial_theme,
    );
    let config_for_window = config.clone();

    let opened = cx.update(|cx| {
        gpui::init(cx);
        orbit_ui::init(cx);
        gpui::open_window(options, cx, move |window, cx| {
            let resolved_theme = OrbitTheme::from_config(&config_for_window, window.appearance());
            apply_theme(resolved_theme, window, cx);
            cx.new(|cx| OrbitShell::new_for_test(&config_for_window, window, cx))
        })
    });
    let Ok((window, view)) = opened else {
        panic!("failed to open OrbitShell test window");
    };

    let table_entity = cx
        .update(|cx| {
            window.update(cx, |_, window, cx| {
                view.update(cx, |shell, cx| {
                    shell.ensure_kit_table_for_view(
                        WorkspaceView::Pods,
                        &initial_theme,
                        window,
                        cx,
                    );
                    shell.resources.pods.table.kit_table.clone()
                })
            })
        })
        .expect("window update should succeed")
        .expect("pods kit_table should be created");

    type SortSpy =
        std::rc::Rc<std::cell::RefCell<Option<(String, Option<crate::components::SortDirection>)>>>;
    let sort_spy: SortSpy = std::rc::Rc::new(std::cell::RefCell::new(None));
    let sort_spy_cb = sort_spy.clone();
    let shell_entity = view.clone();

    cx.update(|cx| {
        let _ = window.update(cx, |_, _window, cx| {
            let cols = views::pods::pod_columns();
            table_entity.update(cx, |table, cx| {
                let kit_cols = cols
                    .iter()
                    .map(|c| {
                        crate::components::data_table::to_kit_column(
                            c,
                            &crate::components::DataTableState::new(),
                        )
                    })
                    .collect();
                let delegate = table.delegate_mut();
                delegate.sync_from(
                    cols,
                    1,
                    0,
                    std::rc::Rc::new(|_| "default/nginx-abc".to_string()),
                    std::rc::Rc::new(|_, _, _| div().into_any_element()),
                    None,
                    None,
                    kit_cols,
                    initial_theme.clone(),
                );
                delegate.on_sort = Some(std::rc::Rc::new(move |col_id, dir, _window, _cx| {
                    *sort_spy_cb.borrow_mut() = Some((col_id.to_string(), dir));
                }));
                let target_shell = shell_entity.clone();
                delegate.on_row_click = Some(std::rc::Rc::new(
                    move |_row_idx, row_key, _event, _window, cx| {
                        target_shell.update(cx, |shell, cx| {
                            shell.resources.pods.table.selected_row_key = Some(row_key.to_string());
                            if let Some((ns, name)) = row_key.as_ref().split_once('/') {
                                shell.open_resource_drawer(
                                    ResourceDrawerTarget::Pod {
                                        name: name.to_string(),
                                        namespace: ns.to_string(),
                                    },
                                    ResourceDrawerTabId::Overview,
                                    cx,
                                );
                            }
                            cx.notify();
                        });
                    },
                ));
                // Simulate mouse-up release after resize
                cx.emit(gpui::component::table::TableEvent::ColumnWidthsChanged(
                    vec![px(260.0), px(120.0)],
                ));
            });
        });
    });

    cx.run_until_parked();

    cx.update(|cx| {
        let shell = view.read(cx);
        assert_eq!(
            shell
                .table_preferences
                .tables
                .get("pods")
                .and_then(|c| c.column_widths.get("name"))
                .copied(),
            Some(260)
        );
    });

    // Emit identical ColumnWidthsChanged again -> no redundant mutation, and immediate sort + row select work
    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            table_entity.update(cx, |table, cx| {
                cx.emit(gpui::component::table::TableEvent::ColumnWidthsChanged(
                    vec![px(260.0), px(120.0)],
                ));
                use gpui::component::table::TableDelegate;
                table.delegate_mut().perform_sort(
                    1,
                    gpui::component::table::ColumnSort::Ascending,
                    window,
                    cx,
                );
                cx.emit(gpui::component::table::TableEvent::SelectRow(0));
            });
        });
    });

    cx.run_until_parked();

    assert_eq!(
        *sort_spy.borrow(),
        Some((
            "name".to_string(),
            Some(crate::components::SortDirection::Asc)
        ))
    );
    cx.update(|cx| {
        let shell = view.read(cx);
        assert_eq!(
            shell.resources.pods.table.selected_row_key.as_deref(),
            Some("default/nginx-abc")
        );
        assert!(!shell.drawer.is_open);
    });

    cx.update(|cx| {
        let _ = window.update(cx, |_, _, cx| {
            table_entity.update(cx, |_, cx| {
                cx.emit(gpui::component::table::TableEvent::DoubleClickedRow(0));
            });
        });
    });

    cx.run_until_parked();

    cx.update(|cx| {
        let shell = view.read(cx);
        assert_eq!(
            shell.resources.pods.table.selected_row_key.as_deref(),
            Some("default/nginx-abc")
        );
        assert!(shell.drawer.is_open);
    });
}

#[gpui::test]
fn test_kit_table_hydration_clamps_persisted_widths_in_narrow_window(
    cx: &mut gpui::TestAppContext,
) {
    let mut config = OrbitConfig::default();
    let mut widths = std::collections::HashMap::new();
    widths.insert("name".to_string(), 1150);
    config.update_table_config(
        "pods",
        orbit_core::config::PersistedTableConfig {
            column_widths: widths,
            ..Default::default()
        },
    );

    let initial_theme = OrbitTheme::from_config(&config, WindowAppearance::Dark);
    let options = OrbitShell::window_options_for_theme(
        gpui::Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            gpui::size(px(760.0), px(640.0)),
        ),
        &initial_theme,
    );
    let config_for_window = config.clone();

    let opened = cx.update(|cx| {
        gpui::init(cx);
        orbit_ui::init(cx);
        gpui::open_window(options, cx, move |window, cx| {
            let resolved_theme = OrbitTheme::from_config(&config_for_window, window.appearance());
            apply_theme(resolved_theme, window, cx);
            cx.new(|cx| OrbitShell::new_for_test(&config_for_window, window, cx))
        })
    });
    let Ok((window, view)) = opened else {
        panic!("failed to open OrbitShell test window");
    };

    let (table_entity, expected_cap, min_w) = cx
        .update(|cx| {
            window.update(cx, |_, window, cx| {
                view.update(cx, |shell, cx| {
                    shell.ensure_kit_table_for_view(
                        WorkspaceView::Pods,
                        &initial_theme,
                        window,
                        cx,
                    );
                    let cols = views::pods::pod_columns();
                    let min_w = cols[0].min_resize_width();
                    let container_w = table_container_width(760.0, &shell.sidebar);
                    let cap = crate::components::hydrated_column_max_width(min_w, container_w);
                    (shell.resources.pods.table.kit_table.clone(), cap, min_w)
                })
            })
        })
        .expect("window update should succeed");
    let table_entity = table_entity.expect("pods kit_table should be created");

    cx.update(|cx| {
        let shell = view.read(cx);
        let hydrated = shell
            .resources
            .pods
            .table
            .column_widths
            .get("name")
            .copied()
            .expect("name width should be hydrated");
        assert!(hydrated < 1150.0);
        assert!(hydrated >= min_w);
        assert_eq!(hydrated, expected_cap);
    });

    // Out-of-bounds ColumnWidthsChanged clamps persisted config to [min_w, MAX_TABLE_COLUMN_WIDTH]
    cx.update(|cx| {
        let _ = window.update(cx, |_, _window, cx| {
            let cols = views::pods::pod_columns();
            table_entity.update(cx, |table, cx| {
                let kit_cols = cols
                    .iter()
                    .map(|c| {
                        crate::components::data_table::to_kit_column(
                            c,
                            &crate::components::DataTableState::new(),
                        )
                    })
                    .collect();
                table.delegate_mut().sync_from(
                    cols,
                    0,
                    0,
                    std::rc::Rc::new(|_| String::new()),
                    std::rc::Rc::new(|_, _, _| div().into_any_element()),
                    None,
                    None,
                    kit_cols,
                    initial_theme.clone(),
                );
                cx.emit(gpui::component::table::TableEvent::ColumnWidthsChanged(
                    vec![px(10.0), px(5000.0)],
                ));
            });
        });
    });

    cx.run_until_parked();

    cx.update(|cx| {
        let shell = view.read(cx);
        let cols = views::pods::pod_columns();
        let persisted = shell
            .table_preferences
            .tables
            .get("pods")
            .expect("pods config should be persisted");
        assert_eq!(
            persisted.column_widths.get("name").copied(),
            Some(cols[0].min_resize_width().round() as u32)
        );
        assert_eq!(
            persisted
                .column_widths
                .get(&cols[1].id.to_string())
                .copied(),
            Some(orbit_core::config::MAX_TABLE_COLUMN_WIDTH)
        );
    });
}

#[gpui::test]
fn test_tab_picker_auto_focuses_text_input_filters_on_type_and_closes_on_escape(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::test::TestWindowExt as _;

    let config = OrbitConfig::default();
    let initial_theme = OrbitTheme::from_config(&config, WindowAppearance::Dark);
    let options = OrbitShell::window_options_for_theme(
        gpui::Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            gpui::size(px(1280.0), px(800.0)),
        ),
        &initial_theme,
    );
    let config_for_window = config.clone();

    let opened = cx.update(|cx| {
        gpui::init(cx);
        orbit_ui::init(cx);
        gpui::open_window(options, cx, move |window, cx| {
            let resolved_theme = OrbitTheme::from_config(&config_for_window, window.appearance());
            apply_theme(resolved_theme, window, cx);
            cx.new(|cx| OrbitShell::new_for_test(&config_for_window, window, cx))
        })
    });
    let Ok((window, view)) = opened else {
        panic!("failed to open OrbitShell test window");
    };

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            view.update(cx, |shell, cx| {
                shell.open_or_toggle_picker(false, window, cx);
            });
            window.render_frame(cx);
        });
    });
    cx.run_until_parked();

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            window.render_frame(cx);
            let picker_cmd = view.read(cx).picker_command_state.clone();
            assert!(view.read(cx).tabs.picker_open);
            assert_eq!(picker_cmd.read(cx).query(cx).as_ref(), "");
            let initial_matches = picker_cmd.read(cx).matched_count();
            assert!(
                initial_matches > 1,
                "expected CommandState to install picker views, got {initial_matches}"
            );

            picker_cmd.update(cx, |cmd, cx| cmd.set_query("deploy", window, cx));
            assert_eq!(picker_cmd.read(cx).query(cx).as_ref(), "deploy");
            assert_eq!(picker_cmd.read(cx).matched_count(), 1);
        });
    });
    cx.run_until_parked();

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            view.update(cx, |shell, cx| {
                shell.close_picker_and_restore_focus(true, window, cx);
            });
            window.render_frame(cx);
        });
    });
    cx.run_until_parked();

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            let picker_cmd = view.read(cx).picker_command_state.clone();
            assert!(!view.read(cx).tabs.picker_open);
            assert_eq!(picker_cmd.read(cx).query(cx).as_ref(), "");
            assert!(view.read(cx).focus_handle.is_focused(window));
        });
    });
}

#[test]
fn test_focus_target_for_namespace_dropdown_transition() {
    assert_eq!(
        focus_target_for_namespace_dropdown_transition(&WorkspaceTab::View(WorkspaceView::Pods).tab_id(), true),
        ShellFocusTarget::NamespaceSearch(WorkspaceTab::View(WorkspaceView::Pods).tab_id().to_string())
    );
    assert_eq!(
        focus_target_for_namespace_dropdown_transition(&WorkspaceTab::View(WorkspaceView::Pods).tab_id(), false),
        ShellFocusTarget::ShellRoot
    );
}

#[gpui::test]
fn test_namespace_dropdown_auto_focuses_text_input_filters_and_closes_on_escape(
    cx: &mut gpui::TestAppContext,
) {
    use crate::components::text_input_focus_handle;
    use gpui::test::{TestEventExt as _, TestWindowExt as _};

    let config = OrbitConfig::default();
    let initial_theme = OrbitTheme::from_config(&config, WindowAppearance::Dark);
    let options = OrbitShell::window_options_for_theme(
        gpui::Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            gpui::size(px(1280.0), px(800.0)),
        ),
        &initial_theme,
    );
    let config_for_window = config.clone();

    let opened = cx.update(|cx| {
        gpui::init(cx);
        orbit_ui::init(cx);
        gpui::open_window(options, cx, move |window, cx| {
            let resolved_theme = OrbitTheme::from_config(&config_for_window, window.appearance());
            apply_theme(resolved_theme, window, cx);
            cx.new(|cx| OrbitShell::new_for_test(&config_for_window, window, cx))
        })
    });
    let Ok((window, view)) = opened else {
        panic!("failed to open OrbitShell test window");
    };

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            view.update(cx, |shell, cx| {
                shell.state.clusters = vec![ClusterInfo {
                    id: "test-ctx".to_string(),
                    name: "test-ctx".to_string(),
                    status: "connected".to_string(),
                    alias: None,
                    tags: Vec::new(),
                    color: None,
                    description: None,
                    server_url: Some("https://127.0.0.1:6443".to_string()),
                    safe_mode: false,
                }];
                shell.state.active_cluster_id = Some("test-ctx".to_string());
                shell.state.connection_state = ClusterConnectionState::Connected {
                    cluster_id: "test-ctx".to_string(),
                    display_name: "test-ctx".to_string(),
                    k8s_version: Some("v1.31.0".to_string()),
                };
                let _ = shell
                    .resources
                    .namespaces
                    .begin_load_for_cluster("test-ctx");
                shell.resources.namespaces.apply_loaded(
                    "test-ctx",
                    1,
                    ["default", "kube-system", "prod-api"]
                        .into_iter()
                        .map(|name| orbit_core::kubernetes::models::NamespaceInfo {
                            name: name.to_string(),
                            status: "Active".to_string(),
                            is_system: name == "kube-system",
                            age: "1d".to_string(),
                            labels: Default::default(),
                            annotations: Default::default(),
                            uid: format!("uid-{name}"),
                            created: "2026-01-01T00:00:00Z".to_string(),
                        })
                        .collect(),
                );
                shell.tabs.activate_cluster("test-ctx");
                shell.select_workspace_view(WorkspaceView::Pods, cx);
                shell.set_namespace_dropdown_open_for(&WorkspaceTab::View(WorkspaceView::Pods).tab_id(), true, window, cx);
            });
            window.render_frame(cx);

            let ns_input = view
                .read(cx)
                .namespace_search_inputs
                .get(&WorkspaceTab::View(WorkspaceView::Pods).tab_id())
                .expect("pods search input created")
                .input
                .clone();
            assert!(
                view.read(cx)
                    .resources
                    .namespaces
                    .is_dropdown_open_for(&WorkspaceTab::View(WorkspaceView::Pods).tab_id())
            );
            assert!(text_input_focus_handle(&ns_input, cx).is_focused(window));

            window.input("prod", cx);
            assert_eq!(ns_input.read(cx).value().as_ref(), "prod");
        });
    });
    cx.run_until_parked();

    cx.update(|cx| {
        let filtered_names: Vec<&str> = view
            .read(cx)
            .resources
            .namespaces
            .filtered_namespaces_for(&WorkspaceTab::View(WorkspaceView::Pods).tab_id())
            .into_iter()
            .map(|ns| ns.name.as_str())
            .collect();
        assert_eq!(filtered_names, vec!["prod-api"]);
        let _ = window.update(cx, |_, window, cx| {
            window.key_down("escape", false, cx);
            window.render_frame(cx);
        });
    });
    cx.run_until_parked();

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            let ns_input = view
                .read(cx)
                .namespace_search_inputs
                .get(&WorkspaceTab::View(WorkspaceView::Pods).tab_id())
                .expect("pods search input retained")
                .input
                .clone();
            assert!(
                !view
                    .read(cx)
                    .resources
                    .namespaces
                    .is_dropdown_open_for(&WorkspaceTab::View(WorkspaceView::Pods).tab_id())
            );
            assert_eq!(
                view.read(cx)
                    .resources
                    .namespaces
                    .search_query_for(&WorkspaceTab::View(WorkspaceView::Pods).tab_id()),
                ""
            );
            assert_eq!(ns_input.read(cx).value().as_ref(), "");
            assert!(view.read(cx).focus_handle.is_focused(window));
        });
    });
}

#[gpui::test]
fn test_set_namespace_dropdown_open_is_idempotent_and_syncs_focus(cx: &mut gpui::TestAppContext) {
    use crate::components::text_input_focus_handle;
    use gpui::test::TestWindowExt as _;

    let config = OrbitConfig::default();
    let initial_theme = OrbitTheme::from_config(&config, WindowAppearance::Dark);
    let options = OrbitShell::window_options_for_theme(
        gpui::Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            gpui::size(px(1280.0), px(800.0)),
        ),
        &initial_theme,
    );
    let config_for_window = config.clone();

    let opened = cx.update(|cx| {
        gpui::init(cx);
        orbit_ui::init(cx);
        gpui::open_window(options, cx, move |window, cx| {
            let resolved_theme = OrbitTheme::from_config(&config_for_window, window.appearance());
            apply_theme(resolved_theme, window, cx);
            cx.new(|cx| OrbitShell::new_for_test(&config_for_window, window, cx))
        })
    });
    let Ok((window, view)) = opened else {
        panic!("failed to open OrbitShell test window");
    };

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            view.update(cx, |shell, cx| {
                shell.state.clusters = vec![ClusterInfo {
                    id: "test-ctx".to_string(),
                    name: "test-ctx".to_string(),
                    status: "connected".to_string(),
                    alias: None,
                    tags: Vec::new(),
                    color: None,
                    description: None,
                    server_url: Some("https://127.0.0.1:6443".to_string()),
                    safe_mode: false,
                }];
                shell.state.active_cluster_id = Some("test-ctx".to_string());
                shell.state.connection_state = ClusterConnectionState::Connected {
                    cluster_id: "test-ctx".to_string(),
                    display_name: "test-ctx".to_string(),
                    k8s_version: Some("v1.31.0".to_string()),
                };
                shell.state.dropdown_open = true;
                let _ = shell
                    .resources
                    .namespaces
                    .begin_load_for_cluster("test-ctx");
                shell.resources.namespaces.apply_loaded(
                    "test-ctx",
                    1,
                    ["default", "kube-system", "prod-api"]
                        .into_iter()
                        .map(|name| orbit_core::kubernetes::models::NamespaceInfo {
                            name: name.to_string(),
                            status: "Active".to_string(),
                            is_system: name == "kube-system",
                            age: "1d".to_string(),
                            labels: Default::default(),
                            annotations: Default::default(),
                            uid: format!("uid-{name}"),
                            created: "2026-01-01T00:00:00Z".to_string(),
                        })
                        .collect(),
                );
                shell.tabs.activate_cluster("test-ctx");
                shell.select_workspace_view(WorkspaceView::Pods, cx);
                shell.set_namespace_dropdown_open_for(&WorkspaceTab::View(WorkspaceView::Pods).tab_id(), true, window, cx);
            });
            window.render_frame(cx);

            let ns_input = view
                .read(cx)
                .namespace_search_inputs
                .get(&WorkspaceTab::View(WorkspaceView::Pods).tab_id())
                .expect("pods search input created")
                .input
                .clone();
            assert!(
                view.read(cx)
                    .resources
                    .namespaces
                    .is_dropdown_open_for(&WorkspaceTab::View(WorkspaceView::Pods).tab_id())
            );
            assert!(!view.read(cx).state.dropdown_open);
            assert!(text_input_focus_handle(&ns_input, cx).is_focused(window));

            // Typing "prod" then calling set_namespace_dropdown_open_for(true) again is a no-op.
            window.input("prod", cx);
            assert_eq!(ns_input.read(cx).value().as_ref(), "prod");

            view.update(cx, |shell, cx| {
                shell.set_namespace_dropdown_open_for(&WorkspaceTab::View(WorkspaceView::Pods).tab_id(), true, window, cx);
            });
            assert!(
                view.read(cx)
                    .resources
                    .namespaces
                    .is_dropdown_open_for(&WorkspaceTab::View(WorkspaceView::Pods).tab_id())
            );
            assert_eq!(ns_input.read(cx).value().as_ref(), "prod");

            // Closing clears search input and restores focus to ShellRoot.
            view.update(cx, |shell, cx| {
                shell.set_namespace_dropdown_open_for(&WorkspaceTab::View(WorkspaceView::Pods).tab_id(), false, window, cx);
            });
            window.render_frame(cx);

            assert!(
                !view
                    .read(cx)
                    .resources
                    .namespaces
                    .is_dropdown_open_for(&WorkspaceTab::View(WorkspaceView::Pods).tab_id())
            );
            assert_eq!(ns_input.read(cx).value().as_ref(), "");
            assert!(view.read(cx).focus_handle.is_focused(window));
        });
    });
}

#[gpui::test]
fn test_namespace_popover_multi_select_stays_open_and_outside_click_closes(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::test::TestWindowExt as _;

    let config = OrbitConfig::default();
    let initial_theme = OrbitTheme::from_config(&config, WindowAppearance::Dark);
    let options = OrbitShell::window_options_for_theme(
        gpui::Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            gpui::size(px(1280.0), px(800.0)),
        ),
        &initial_theme,
    );
    let config_for_window = config.clone();

    let opened = cx.update(|cx| {
        gpui::init(cx);
        orbit_ui::init(cx);
        gpui::open_window(options, cx, move |window, cx| {
            let resolved_theme = OrbitTheme::from_config(&config_for_window, window.appearance());
            apply_theme(resolved_theme, window, cx);
            cx.new(|cx| OrbitShell::new_for_test(&config_for_window, window, cx))
        })
    });
    let Ok((window, view)) = opened else {
        panic!("failed to open OrbitShell test window");
    };

    let dispatch_click = |window: &mut Window, cx: &mut App, pos: gpui::Point<gpui::Pixels>| {
        let _ = window.dispatch_event(
            gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
                button: gpui::MouseButton::Left,
                position: pos,
                modifiers: gpui::Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            }),
            cx,
        );
        let _ = window.dispatch_event(
            gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
                position: pos,
                button: gpui::MouseButton::Left,
                modifiers: gpui::Modifiers::default(),
                click_count: 1,
            }),
            cx,
        );
    };

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            view.update(cx, |shell, cx| {
                shell.state.clusters = vec![ClusterInfo {
                    id: "test-ctx".to_string(),
                    name: "test-ctx".to_string(),
                    status: "connected".to_string(),
                    alias: None,
                    tags: Vec::new(),
                    color: None,
                    description: None,
                    server_url: Some("https://127.0.0.1:6443".to_string()),
                    safe_mode: false,
                }];
                shell.state.active_cluster_id = Some("test-ctx".to_string());
                shell.state.connection_state = ClusterConnectionState::Connected {
                    cluster_id: "test-ctx".to_string(),
                    display_name: "test-ctx".to_string(),
                    k8s_version: Some("v1.31.0".to_string()),
                };
                let _ = shell
                    .resources
                    .namespaces
                    .begin_load_for_cluster("test-ctx");
                shell.resources.namespaces.apply_loaded(
                    "test-ctx",
                    1,
                    ["default", "kube-system", "prod-api"]
                        .into_iter()
                        .map(|name| orbit_core::kubernetes::models::NamespaceInfo {
                            name: name.to_string(),
                            status: "Active".to_string(),
                            is_system: name == "kube-system",
                            age: "1d".to_string(),
                            labels: Default::default(),
                            annotations: Default::default(),
                            uid: format!("uid-{name}"),
                            created: "2026-01-01T00:00:00Z".to_string(),
                        })
                        .collect(),
                );
                shell.tabs.activate_cluster("test-ctx");
                shell.select_workspace_view(WorkspaceView::Pods, cx);
            });
            window.render_frame(cx);

            // 1. Clicking #namespace-selector-btn-view:pods opens popover and renders menu + All option.
            let trigger_center = window
                .find(namespace_selector_btn_id(&WorkspaceTab::View(WorkspaceView::Pods).tab_id()))
                .bounds()
                .center();
            dispatch_click(window, cx, trigger_center);
            window.render_frame(cx);

            assert!(
                view.read(cx)
                    .resources
                    .namespaces
                    .is_dropdown_open_for(&WorkspaceTab::View(WorkspaceView::Pods).tab_id())
            );
            assert!(
                window
                    .try_find(namespace_dropdown_menu_id(&WorkspaceTab::View(WorkspaceView::Pods).tab_id()))
                    .is_some()
            );
            assert!(
                window
                    .try_find(namespace_option_all_id(&WorkspaceTab::View(WorkspaceView::Pods).tab_id()))
                    .is_some()
            );

            // 2. Clicking a namespace row selects it and keeps the popover open.
            let row_center = window
                .find(namespace_option_row_id(&WorkspaceTab::View(WorkspaceView::Pods).tab_id(), 0))
                .bounds()
                .center();
            dispatch_click(window, cx, row_center);
            window.render_frame(cx);

            assert!(
                view.read(cx)
                    .resources
                    .namespaces
                    .is_dropdown_open_for(&WorkspaceTab::View(WorkspaceView::Pods).tab_id())
            );
            assert!(
                !view
                    .read(cx)
                    .resources
                    .namespaces
                    .view_filter(WorkspaceView::Pods)
                    .is_all_namespaces()
            );

            // 3. Typing a query then clicking outside closes the popover and clears search input.
            window.input("prod", cx);
            let ns_input = view
                .read(cx)
                .namespace_search_inputs
                .get(&WorkspaceTab::View(WorkspaceView::Pods).tab_id())
                .expect("pods search input created")
                .input
                .clone();
            assert_eq!(ns_input.read(cx).value().as_ref(), "prod");

            dispatch_click(window, cx, gpui::point(px(1200.0), px(700.0)));
            window.render_frame(cx);

            assert!(
                !view
                    .read(cx)
                    .resources
                    .namespaces
                    .is_dropdown_open_for(&WorkspaceTab::View(WorkspaceView::Pods).tab_id())
            );
            assert_eq!(ns_input.read(cx).value().as_ref(), "");
        });
    });
}

#[gpui::test]
fn test_in_view_namespace_trigger_renders_only_for_namespaced_views_and_closes_on_tab_or_cluster_switch(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::test::TestWindowExt as _;

    let config = OrbitConfig::default();
    let initial_theme = OrbitTheme::from_config(&config, WindowAppearance::Dark);
    let options = OrbitShell::window_options_for_theme(
        gpui::Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            gpui::size(px(1280.0), px(800.0)),
        ),
        &initial_theme,
    );
    let config_for_window = config.clone();

    let opened = cx.update(|cx| {
        gpui::init(cx);
        orbit_ui::init(cx);
        gpui::open_window(options, cx, move |window, cx| {
            let resolved_theme = OrbitTheme::from_config(&config_for_window, window.appearance());
            apply_theme(resolved_theme, window, cx);
            cx.new(|cx| OrbitShell::new_for_test(&config_for_window, window, cx))
        })
    });
    let Ok((window, view)) = opened else {
        panic!("failed to open OrbitShell test window");
    };

    cx.update(|cx| {
        view.update(cx, |shell, cx| {
            shell.state.clusters = vec![
                ClusterInfo {
                    id: "test-ctx".to_string(),
                    name: "test-ctx".to_string(),
                    status: "connected".to_string(),
                    alias: None,
                    tags: Vec::new(),
                    color: None,
                    description: None,
                    server_url: Some("https://127.0.0.1:6443".to_string()),
                    safe_mode: false,
                },
                ClusterInfo {
                    id: "staging-ctx".to_string(),
                    name: "staging-ctx".to_string(),
                    status: "disconnected".to_string(),
                    alias: None,
                    tags: Vec::new(),
                    color: None,
                    description: None,
                    server_url: Some("https://127.0.0.1:6444".to_string()),
                    safe_mode: false,
                },
            ];
            shell.state.active_cluster_id = Some("test-ctx".to_string());
            shell.state.connection_state = ClusterConnectionState::Connected {
                cluster_id: "test-ctx".to_string(),
                display_name: "test-ctx".to_string(),
                k8s_version: Some("v1.31.0".to_string()),
            };
            let _ = shell
                .resources
                .namespaces
                .begin_load_for_cluster("test-ctx");
            shell.resources.namespaces.apply_loaded(
                "test-ctx",
                1,
                ["default", "kube-system", "prod-api"]
                    .into_iter()
                    .map(|name| orbit_core::kubernetes::models::NamespaceInfo {
                        name: name.to_string(),
                        status: "Active".to_string(),
                        is_system: name == "kube-system",
                        age: "1d".to_string(),
                        labels: Default::default(),
                        annotations: Default::default(),
                        uid: format!("uid-{name}"),
                        created: "2026-01-01T00:00:00Z".to_string(),
                    })
                    .collect(),
            );
            shell.tabs.activate_cluster("test-ctx");
            shell.select_workspace_view(WorkspaceView::Pods, cx);
        });
    });

    // 1. Pods (full-bleed namespaced) renders namespace trigger in-view (below titlebar).
    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            window.render_frame(cx);
            let titlebar = window.find("orbit-custom-titlebar").bounds();
            let ns_btn = window
                .try_find(namespace_selector_btn_id(&WorkspaceTab::View(WorkspaceView::Pods).tab_id()))
                .expect("Pods must render in-view namespace-selector-btn");
            assert!(
                ns_btn.bounds().top() >= titlebar.bottom(),
                "namespace-selector-btn must render below the global titlebar"
            );

            // Open dropdown and select "prod-api" on Pods.
            view.update(cx, |shell, cx| {
                shell.set_namespace_dropdown_open_for(&WorkspaceTab::View(WorkspaceView::Pods).tab_id(), true, window, cx);
                let updated = shell
                    .resources
                    .namespaces
                    .toggle_namespace_for_view(WorkspaceView::Pods, "prod-api");
                assert!(updated.is_some());
            });
            assert!(
                view.read(cx)
                    .resources
                    .namespaces
                    .is_dropdown_open_for(&WorkspaceTab::View(WorkspaceView::Pods).tab_id())
            );
        });
    });

    // 2. Switching to WorkloadsOverview (non-full-bleed namespaced) closes dropdown,
    //    preserves Pods' independent selection, and renders the trigger in-view.
    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            view.update(cx, |shell, cx| {
                shell.select_workspace_view(WorkspaceView::WorkloadsOverview, cx);
            });
            window.render_frame(cx);

            let shell_read = view.read(cx);
            assert!(!shell_read.resources.namespaces.is_dropdown_open());
            assert_eq!(
                shell_read
                    .resources
                    .namespaces
                    .view_filter(WorkspaceView::Pods)
                    .summary_label(),
                "prod-api"
            );
            assert!(
                shell_read
                    .resources
                    .namespaces
                    .view_filter(WorkspaceView::WorkloadsOverview)
                    .is_all_namespaces()
            );

            let titlebar = window.find("orbit-custom-titlebar").bounds();
            let ns_btn = window
                .try_find(namespace_selector_btn_id(&WorkspaceTab::View(WorkspaceView::WorkloadsOverview).tab_id()))
                .expect("WorkloadsOverview must render in-view namespace-selector-btn");
            assert!(ns_btn.bounds().top() >= titlebar.bottom());

            // Command Palette namespace filtering operates on active namespaced tab view.
            view.update(cx, |shell, cx| {
                shell.execute_command_palette_action(
                    CommandPaletteAction::ToggleNamespace("default".to_string()),
                    window,
                    cx,
                );
            });
            assert_eq!(
                view.read(cx)
                    .resources
                    .namespaces
                    .view_filter(WorkspaceView::WorkloadsOverview)
                    .summary_label(),
                "default"
            );
            assert_eq!(
                view.read(cx)
                    .resources
                    .namespaces
                    .view_filter(WorkspaceView::Pods)
                    .summary_label(),
                "prod-api"
            );

            // Reset to All Namespaces via Command Palette.
            view.update(cx, |shell, cx| {
                shell.execute_command_palette_action(
                    CommandPaletteAction::SelectAllNamespaces,
                    window,
                    cx,
                );
            });
            assert!(
                view.read(cx)
                    .resources
                    .namespaces
                    .view_filter(WorkspaceView::WorkloadsOverview)
                    .is_all_namespaces()
            );
        });
    });

    // 3. StorageOverview (non-full-bleed namespaced) renders namespace trigger in-view.
    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            view.update(cx, |shell, cx| {
                shell.select_workspace_view(WorkspaceView::StorageOverview, cx);
            });
            window.render_frame(cx);
            let titlebar = window.find("orbit-custom-titlebar").bounds();
            let ns_btn = window
                .try_find(namespace_selector_btn_id(&WorkspaceTab::View(WorkspaceView::StorageOverview).tab_id()))
                .expect("StorageOverview must render in-view namespace-selector-btn");
            assert!(ns_btn.bounds().top() >= titlebar.bottom());
        });
    });

    // 4. Non-namespaced views (Nodes, Overview, PortForward) never render namespace trigger.
    for non_namespaced in [
        WorkspaceView::Nodes,
        WorkspaceView::Overview,
        WorkspaceView::PortForward,
    ] {
        cx.update(|cx| {
            let _ = window.update(cx, |_, window, cx| {
                view.update(cx, |shell, cx| {
                    shell.select_workspace_view(non_namespaced, cx);
                });
                window.render_frame(cx);
                let tab_id = crate::navigation::WorkspaceTab::View(non_namespaced).tab_id();
                assert!(
                    window
                        .try_find(namespace_selector_btn_id(&tab_id))
                        .is_none(),
                    "{non_namespaced:?} must not render namespace-selector-btn"
                );
            });
        });
    }

    // 5. Switching clusters closes any open namespace dropdown.
    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            view.update(cx, |shell, cx| {
                shell.select_workspace_view(WorkspaceView::Pods, cx);
                shell.set_namespace_dropdown_open_for(&WorkspaceTab::View(WorkspaceView::Pods).tab_id(), true, window, cx);
            });
            assert!(
                view.read(cx)
                    .resources
                    .namespaces
                    .is_dropdown_open_for(&WorkspaceTab::View(WorkspaceView::Pods).tab_id())
            );
            view.update(cx, |shell, cx| {
                shell.select_cluster("staging-ctx", cx);
            });
            assert!(!view.read(cx).resources.namespaces.is_dropdown_open());
        });
    });
}

#[gpui::test]
fn test_split_view_namespace_triggers_show_independent_labels_and_open_independently(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::test::{TestEventExt as _, TestWindowExt as _};

    let config = OrbitConfig::default();
    let initial_theme = OrbitTheme::from_config(&config, WindowAppearance::Dark);
    let options = OrbitShell::window_options_for_theme(
        gpui::Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            gpui::size(px(1440.0), px(900.0)),
        ),
        &initial_theme,
    );
    let config_for_window = config.clone();

    let opened = cx.update(|cx| {
        gpui::init(cx);
        orbit_ui::init(cx);
        gpui::open_window(options, cx, move |window, cx| {
            let resolved_theme = OrbitTheme::from_config(&config_for_window, window.appearance());
            apply_theme(resolved_theme, window, cx);
            cx.new(|cx| OrbitShell::new_for_test(&config_for_window, window, cx))
        })
    });
    let Ok((window, view)) = opened else {
        panic!("failed to open OrbitShell test window");
    };

    let dispatch_click = |window: &mut Window, cx: &mut App, pos: gpui::Point<gpui::Pixels>| {
        let _ = window.dispatch_event(
            gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
                button: gpui::MouseButton::Left,
                position: pos,
                modifiers: gpui::Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            }),
            cx,
        );
        let _ = window.dispatch_event(
            gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
                position: pos,
                button: gpui::MouseButton::Left,
                modifiers: gpui::Modifiers::default(),
                click_count: 1,
            }),
            cx,
        );
    };

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            view.update(cx, |shell, cx| {
                shell.state.clusters = vec![ClusterInfo {
                    id: "test-ctx".to_string(),
                    name: "test-ctx".to_string(),
                    status: "connected".to_string(),
                    alias: None,
                    tags: Vec::new(),
                    color: None,
                    description: None,
                    server_url: Some("https://127.0.0.1:6443".to_string()),
                    safe_mode: false,
                }];
                shell.state.active_cluster_id = Some("test-ctx".to_string());
                shell.state.connection_state = ClusterConnectionState::Connected {
                    cluster_id: "test-ctx".to_string(),
                    display_name: "test-ctx".to_string(),
                    k8s_version: Some("v1.31.0".to_string()),
                };
                let _ = shell
                    .resources
                    .namespaces
                    .begin_load_for_cluster("test-ctx");
                shell.resources.namespaces.apply_loaded(
                    "test-ctx",
                    1,
                    ["default", "kube-system", "prod-api"]
                        .into_iter()
                        .map(|name| orbit_core::kubernetes::models::NamespaceInfo {
                            name: name.to_string(),
                            status: "Active".to_string(),
                            is_system: name == "kube-system",
                            age: "1d".to_string(),
                            labels: Default::default(),
                            annotations: Default::default(),
                            uid: format!("uid-{name}"),
                            created: "2026-01-01T00:00:00Z".to_string(),
                        })
                        .collect(),
                );
                shell.tabs.activate_cluster("test-ctx");
                shell.select_workspace_view(WorkspaceView::Deployments, cx);
                shell.select_workspace_view(WorkspaceView::Pods, cx);
                shell
                    .resources
                    .namespaces
                    .set_single_namespace_for_view(WorkspaceView::Deployments, "prod-api");
            });
            window.render_frame(cx);
            view.update(cx, |shell, cx| {
                shell.split_dock_pane(
                    None,
                    crate::shell::dock::SplitDirection::Right,
                    window,
                    cx,
                );
            });
            window.render_frame(cx);
            window.render_frame(cx);

            // Both triggers render independently with their own labels.
            let pods_btn = window.find(namespace_selector_btn_id(&WorkspaceTab::View(WorkspaceView::Pods).tab_id()));
            let deploys_btn = window.find(namespace_selector_btn_id(&WorkspaceTab::View(WorkspaceView::Deployments).tab_id()));
            assert_eq!(
                view.read(cx)
                    .resources
                    .namespaces
                    .view_filter(WorkspaceView::Deployments)
                    .summary_label(),
                "prod-api"
            );
            assert_eq!(
                view.read(cx)
                    .resources
                    .namespaces
                    .view_filter(WorkspaceView::Pods)
                    .summary_label(),
                "All Namespaces"
            );

            // Clicking Pods opens ONLY Pods.
            dispatch_click(window, cx, pods_btn.bounds().center());
            window.render_frame(cx);
            assert!(
                view.read(cx)
                    .resources
                    .namespaces
                    .is_dropdown_open_for(&WorkspaceTab::View(WorkspaceView::Pods).tab_id())
            );
            assert!(
                !view
                    .read(cx)
                    .resources
                    .namespaces
                    .is_dropdown_open_for(&WorkspaceTab::View(WorkspaceView::Deployments).tab_id())
            );

            // Clicking Deployments while Pods is open keeps BOTH popovers open.
            dispatch_click(window, cx, deploys_btn.bounds().center());
            window.render_frame(cx);
            assert!(
                view.read(cx)
                    .resources
                    .namespaces
                    .is_dropdown_open_for(&WorkspaceTab::View(WorkspaceView::Pods).tab_id())
            );
            assert!(
                view.read(cx)
                    .resources
                    .namespaces
                    .is_dropdown_open_for(&WorkspaceTab::View(WorkspaceView::Deployments).tab_id())
            );
            assert!(
                window
                    .try_find(namespace_dropdown_menu_id(&WorkspaceTab::View(WorkspaceView::Pods).tab_id()))
                    .is_some()
            );
            assert!(
                window
                    .try_find(namespace_dropdown_menu_id(&WorkspaceTab::View(WorkspaceView::Deployments).tab_id()))
                    .is_some()
            );

            // Typing into Deployments search does not affect Pods search.
            let deploy_input = view
                .read(cx)
                .namespace_search_inputs
                .get(&WorkspaceTab::View(WorkspaceView::Deployments).tab_id())
                .expect("deployments search input exists")
                .input
                .clone();
            assert!(
                crate::components::text_input_focus_handle(&deploy_input, cx).is_focused(window),
                "deployments namespace search input should be focused"
            );
            window.input("kube", cx);
            assert_eq!(deploy_input.read(cx).value().as_ref(), "kube");
        });
    });
    cx.run_until_parked();

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            assert_eq!(
                view.read(cx)
                    .resources
                    .namespaces
                    .search_query_for(&WorkspaceTab::View(WorkspaceView::Deployments).tab_id()),
                "kube"
            );
            assert_eq!(
                view.read(cx)
                    .resources
                    .namespaces
                    .search_query_for(&WorkspaceTab::View(WorkspaceView::Pods).tab_id()),
                ""
            );

            // Toggling row 0 in Pods mutates Pods only.
            let pods_row = window
                .find(namespace_option_row_id(&WorkspaceTab::View(WorkspaceView::Pods).tab_id(), 0))
                .bounds()
                .center();
            dispatch_click(window, cx, pods_row);
            window.render_frame(cx);
            assert_eq!(
                view.read(cx)
                    .resources
                    .namespaces
                    .view_filter(WorkspaceView::Pods)
                    .summary_label(),
                "default"
            );
            assert_eq!(
                view.read(cx)
                    .resources
                    .namespaces
                    .view_filter(WorkspaceView::Deployments)
                    .summary_label(),
                "prod-api"
            );

            // Pressing Escape while Deployments popover is focused closes only Deployments.
            let deploy_input = view
                .read(cx)
                .namespace_search_inputs
                .get(&WorkspaceTab::View(WorkspaceView::Deployments).tab_id())
                .expect("deployments search input exists")
                .input
                .clone();
            crate::components::text_input_focus_handle(&deploy_input, cx).focus(window, cx);
            window.key_down("escape", false, cx);
            window.render_frame(cx);
            assert!(
                !view
                    .read(cx)
                    .resources
                    .namespaces
                    .is_dropdown_open_for(&WorkspaceTab::View(WorkspaceView::Deployments).tab_id())
            );
            assert!(
                view.read(cx)
                    .resources
                    .namespaces
                    .is_dropdown_open_for(&WorkspaceTab::View(WorkspaceView::Pods).tab_id())
            );

            // Clicking outside closes all remaining open popovers.
            dispatch_click(window, cx, gpui::point(px(10.0), px(880.0)));
            window.render_frame(cx);
            assert!(!view.read(cx).resources.namespaces.is_dropdown_open());
        });
    });
}

#[gpui::test]
fn test_filter_by_namespace_for_view_targets_explicit_pane_not_active_tab(
    cx: &mut gpui::TestAppContext,
) {
    let config = OrbitConfig::default();
    let initial_theme = OrbitTheme::from_config(&config, WindowAppearance::Dark);
    let options = OrbitShell::window_options_for_theme(
        gpui::Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            gpui::size(px(1280.0), px(800.0)),
        ),
        &initial_theme,
    );
    let config_for_window = config.clone();

    let opened = cx.update(|cx| {
        gpui::init(cx);
        orbit_ui::init(cx);
        gpui::open_window(options, cx, move |window, cx| {
            let resolved_theme = OrbitTheme::from_config(&config_for_window, window.appearance());
            apply_theme(resolved_theme, window, cx);
            cx.new(|cx| OrbitShell::new_for_test(&config_for_window, window, cx))
        })
    });
    let Ok((window, view)) = opened else {
        panic!("failed to open OrbitShell test window");
    };

    cx.update(|cx| {
        let _ = window.update(cx, |_, _window, cx| {
            view.update(cx, |shell, cx| {
                let _ = shell
                    .resources
                    .namespaces
                    .begin_load_for_cluster("test-ctx");
                shell.tabs.activate_cluster("test-ctx");
                shell.select_workspace_view(WorkspaceView::Deployments, cx);
                shell.filter_by_namespace_for_view(WorkspaceView::Pods, "prod-api", cx);
            });

            let shell = view.read(cx);
            assert_eq!(
                shell
                    .resources
                    .namespaces
                    .view_filter(WorkspaceView::Pods)
                    .summary_label(),
                "prod-api"
            );
            assert_eq!(
                shell
                    .resources
                    .namespaces
                    .view_filter(WorkspaceView::Deployments)
                    .summary_label(),
                "All Namespaces"
            );
        });
    });
}

fn open_inline_edit_test_shell(
    cx: &mut gpui::TestAppContext,
) -> (
    gpui::AnyWindowHandle,
    gpui::Entity<OrbitShell>,
    tokio::sync::mpsc::UnboundedReceiver<ClusterBridgeCommand>,
) {
    let config = OrbitConfig::default();
    let initial_theme = OrbitTheme::from_config(&config, gpui::WindowAppearance::Dark);
    let options = OrbitShell::window_options_for_theme(
        gpui::Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            gpui::size(px(1280.0), px(800.0)),
        ),
        &initial_theme,
    );
    let config_for_window = config.clone();
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();

    let opened = cx.update(|cx| {
        gpui::init(cx);
        orbit_ui::init(cx);
        gpui::open_window(options, cx, move |window, cx| {
            let resolved_theme = OrbitTheme::from_config(&config_for_window, window.appearance());
            apply_theme(resolved_theme, window, cx);
            cx.new(|cx| OrbitShell::new_for_test(&config_for_window, window, cx))
        })
    });
    let Ok((window, view)) = opened else {
        panic!("failed to open OrbitShell test window");
    };
    let tx_for_setup = tx.clone();
    cx.update(|cx| {
        view.update(cx, |shell, cx| {
            shell.command_tx = tx_for_setup;
            shell.state.clusters = vec![ClusterInfo {
                id: "test-ctx".to_string(),
                name: "test-ctx".to_string(),
                status: "connected".to_string(),
                alias: None,
                tags: Vec::new(),
                color: None,
                description: None,
                server_url: Some("https://127.0.0.1:6443".to_string()),
                safe_mode: false,
            }];
            shell.state.active_cluster_id = Some("test-ctx".to_string());
            shell.state.connection_state = ClusterConnectionState::Connected {
                cluster_id: "test-ctx".to_string(),
                display_name: "test-ctx".to_string(),
                k8s_version: Some("v1.31.0".to_string()),
            };
            shell.resources.deployments.deployments =
                vec![orbit_core::kubernetes::models::DeploymentInfo {
                    kind: "Deployment".to_string(),
                    name: "web".to_string(),
                    namespace: "default".to_string(),
                    status: "Running".to_string(),
                    replicas: orbit_core::kubernetes::models::Replicas {
                        current: 2,
                        desired: 2,
                    },
                    up_to_date: 2,
                    available: 2,
                    strategy: None,
                    images: vec!["nginx:1.25".to_string()],
                    containers: vec![orbit_core::kubernetes::models::ContainerImageInfo {
                        name: "app".to_string(),
                        image: "nginx:1.25".to_string(),
                    }],
                    age: "1d".to_string(),
                    conditions: None,
                    min_ready_seconds: 0,
                    revision_history: None,
                    labels: Default::default(),
                    annotations: Default::default(),
                    ports: Vec::new(),
                    paused: false,
                }];
            shell.resources.daemonsets.daemonsets =
                vec![orbit_core::kubernetes::models::DaemonSetInfo {
                    kind: "DaemonSet".to_string(),
                    name: "fluentd".to_string(),
                    namespace: "kube-system".to_string(),
                    status: "Running".to_string(),
                    replicas: orbit_core::kubernetes::models::DaemonSetReplicas {
                        desired: 3,
                        current: 3,
                        ready: 3,
                        up_to_date: 3,
                        available: 3,
                    },
                    images: vec!["fluent/fluentd:v1.16".to_string()],
                    containers: vec![orbit_core::kubernetes::models::ContainerImageInfo {
                        name: "fluentd".to_string(),
                        image: "fluent/fluentd:v1.16".to_string(),
                    }],
                    age: "1d".to_string(),
                    labels: Default::default(),
                    annotations: Default::default(),
                }];
            shell.tabs.activate_cluster("test-ctx");
            shell.select_workspace_view(WorkspaceView::Deployments, cx);
            cx.notify();
        });
    });
    (window, view, rx)
}

#[gpui::test]
fn test_inline_edit_escape_cancels_active_edit_without_closing_drawer(
    cx: &mut gpui::TestAppContext,
) {
    let (window, view, _rx) = open_inline_edit_test_shell(cx);

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            view.update(cx, |shell, cx| {
                shell.open_resource_drawer(
                    ResourceDrawerTarget::Deployment {
                        name: "web".to_string(),
                        namespace: "default".to_string(),
                    },
                    ResourceDrawerTabId::Overview,
                    cx,
                );
                shell.begin_inline_replicas_edit(
                    "Deployment".to_string(),
                    "default".to_string(),
                    "web".to_string(),
                    2,
                    window,
                    cx,
                );
                assert!(shell.inline_edit.is_active());
                assert!(shell.drawer.is_open);
                shell.cancel_inline_edit(window, cx);
            });
        });
    });
    cx.run_until_parked();

    cx.update(|cx| {
        assert!(!view.read(cx).inline_edit.is_active());
        assert!(
            view.read(cx).drawer.is_open,
            "Canceling inline edit must not close the resource drawer"
        );
    });
}

#[gpui::test]
fn test_inline_edit_commit_scale_dispatches_scale_workload_command(cx: &mut gpui::TestAppContext) {
    let (window, view, mut rx) = open_inline_edit_test_shell(cx);

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            view.update(cx, |shell, cx| {
                shell.begin_inline_replicas_edit(
                    "Deployment".to_string(),
                    "default".to_string(),
                    "web".to_string(),
                    2,
                    window,
                    cx,
                );
                shell.inline_edit.update_draft("5");
                shell.commit_inline_edit(window, cx);
            });
        });
    });
    cx.run_until_parked();

    let mut found = false;
    while let Ok(cmd) = rx.try_recv() {
        if let ClusterBridgeCommand::ScaleWorkload {
            cluster_id,
            namespace,
            kind,
            name,
            replicas,
        } = cmd
        {
            assert_eq!(cluster_id, "test-ctx");
            assert_eq!(namespace, "default");
            assert_eq!(kind, "Deployment");
            assert_eq!(name, "web");
            assert_eq!(replicas, 5);
            found = true;
        }
    }
    assert!(found, "expected ScaleWorkload command to be dispatched");
    cx.update(|cx| {
        assert!(!view.read(cx).inline_edit.is_active());
    });
}

#[gpui::test]
fn test_inline_edit_commit_image_dispatches_update_workload_image_command(
    cx: &mut gpui::TestAppContext,
) {
    let (window, view, mut rx) = open_inline_edit_test_shell(cx);

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            view.update(cx, |shell, cx| {
                shell.select_workspace_view(WorkspaceView::DaemonSets, cx);
                shell.begin_inline_image_edit(
                    "DaemonSet".to_string(),
                    "kube-system".to_string(),
                    "fluentd".to_string(),
                    vec![orbit_core::kubernetes::models::ContainerImageInfo {
                        name: "fluentd".to_string(),
                        image: "fluent/fluentd:v1.16".to_string(),
                    }],
                    vec!["fluent/fluentd:v1.16".to_string()],
                    window,
                    cx,
                );
                shell.inline_edit.update_draft("fluent/fluentd:v1.17");
                shell.commit_inline_edit(window, cx);
            });
        });
    });
    cx.run_until_parked();

    let mut found = false;
    while let Ok(cmd) = rx.try_recv() {
        if let ClusterBridgeCommand::UpdateWorkloadImage {
            cluster_id,
            namespace,
            kind,
            name,
            container_name,
            image,
        } = cmd
        {
            assert_eq!(cluster_id, "test-ctx");
            assert_eq!(namespace, "kube-system");
            assert_eq!(kind, "DaemonSet");
            assert_eq!(name, "fluentd");
            assert_eq!(container_name, "fluentd");
            assert_eq!(image, "fluent/fluentd:v1.17");
            found = true;
        }
    }
    assert!(
        found,
        "expected UpdateWorkloadImage command to be dispatched"
    );
    cx.update(|cx| {
        assert!(!view.read(cx).inline_edit.is_active());
    });
}

#[gpui::test]
fn test_inline_edit_invalid_input_does_not_dispatch_and_retains_error(
    cx: &mut gpui::TestAppContext,
) {
    let (window, view, mut rx) = open_inline_edit_test_shell(cx);

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            view.update(cx, |shell, cx| {
                shell.begin_inline_replicas_edit(
                    "Deployment".to_string(),
                    "default".to_string(),
                    "web".to_string(),
                    2,
                    window,
                    cx,
                );
                shell.inline_edit.update_draft("not-a-number");
                shell.commit_inline_edit(window, cx);
                assert!(shell.inline_edit.is_active());
                assert!(shell.inline_edit.active_error().is_some());
            });
        });
    });
    cx.run_until_parked();

    while let Ok(cmd) = rx.try_recv() {
        assert!(
            !matches!(cmd, ClusterBridgeCommand::ScaleWorkload { .. }),
            "invalid input must not dispatch ScaleWorkload"
        );
    }
}

#[gpui::test]
fn test_switching_view_cancels_active_inline_edit(cx: &mut gpui::TestAppContext) {
    let (window, view, _rx) = open_inline_edit_test_shell(cx);

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            view.update(cx, |shell, cx| {
                shell.begin_inline_replicas_edit(
                    "Deployment".to_string(),
                    "default".to_string(),
                    "web".to_string(),
                    2,
                    window,
                    cx,
                );
                assert!(shell.inline_edit.is_active());
                shell.select_workspace_view(WorkspaceView::Pods, cx);
                assert!(!shell.inline_edit.is_active());
            });
        });
    });
}

#[gpui::test]
fn test_reset_page_for_workloads_and_nodes_views_on_namespace_change(
    cx: &mut gpui::TestAppContext,
) {
    let (window, view, _rx) = open_inline_edit_test_shell(cx);

    cx.update(|cx| {
        let _ = window.update(cx, |_, _window, cx| {
            view.update(cx, |shell, _cx| {
                shell.resources.daemonsets.table.pagination.first = 25;
                shell.resources.statefulsets.table.pagination.first = 25;
                shell.resources.replicasets.table.pagination.first = 25;
                shell.resources.jobs.table.pagination.first = 25;
                shell.resources.cronjobs.table.pagination.first = 25;
                shell.resources.list_views.hpas.table.pagination.first = 25;
                shell.resources.nodes.table.pagination.first = 25;

                for v in [
                    WorkspaceView::DaemonSets,
                    WorkspaceView::StatefulSets,
                    WorkspaceView::ReplicaSets,
                    WorkspaceView::Jobs,
                    WorkspaceView::CronJobs,
                    WorkspaceView::Hpas,
                    WorkspaceView::Nodes,
                ] {
                    shell.reset_page_for_view(v);
                }

                assert_eq!(shell.resources.daemonsets.table.pagination.first, 0);
                assert_eq!(shell.resources.statefulsets.table.pagination.first, 0);
                assert_eq!(shell.resources.replicasets.table.pagination.first, 0);
                assert_eq!(shell.resources.jobs.table.pagination.first, 0);
                assert_eq!(shell.resources.cronjobs.table.pagination.first, 0);
                assert_eq!(shell.resources.list_views.hpas.table.pagination.first, 0);
                assert_eq!(shell.resources.nodes.table.pagination.first, 0);
            });
        });
    });
}

#[gpui::test]
fn test_exemplar_table_wiring_covers_workloads_and_nodes(cx: &mut gpui::TestAppContext) {
    use orbit_core::config::{PersistedClusterTableFilters, PersistedTableConfig};
    use std::collections::HashMap;

    let (window, view, _rx) = open_inline_edit_test_shell(cx);

    cx.update(|cx| {
        let _ = window.update(cx, |_, _window, cx| {
            view.update(cx, |shell, _cx| {
                let cases = [
                    (WorkspaceView::DaemonSets, "daemonsets"),
                    (WorkspaceView::StatefulSets, "statefulsets"),
                    (WorkspaceView::ReplicaSets, "replicasets"),
                    (WorkspaceView::Jobs, "jobs"),
                    (WorkspaceView::CronJobs, "cronjobs"),
                    (WorkspaceView::Hpas, "hpas"),
                    (WorkspaceView::Nodes, "nodes"),
                    (WorkspaceView::ServiceAccounts, "service_accounts"),
                    (WorkspaceView::Roles, "roles"),
                    (WorkspaceView::RoleBindings, "role_bindings"),
                    (WorkspaceView::ClusterRoles, "cluster_roles"),
                    (WorkspaceView::ClusterRoleBindings, "cluster_role_bindings"),
                ];

                let mut cluster_filters = HashMap::new();
                for &(_, table_id) in &cases {
                    shell.table_preferences.tables.insert(
                        table_id.to_string(),
                        PersistedTableConfig {
                            page_size: Some(50),
                            ..Default::default()
                        },
                    );
                    cluster_filters.insert(
                        table_id.to_string(),
                        PersistedClusterTableFilters {
                            search_query: format!("q-{table_id}"),
                            extra_filters: HashMap::new(),
                        },
                    );
                }
                shell
                    .table_preferences
                    .clusters
                    .insert("test-ctx".to_string(), cluster_filters);

                shell.hydrate_exemplar_tables();

                for (workspace_view, expected_id) in cases {
                    let (table_id, table_state, cols) = shell
                        .exemplar_table_mut(workspace_view)
                        .unwrap_or_else(|| panic!("expected exemplar_table_mut for {expected_id}"));
                    assert_eq!(table_id, expected_id);
                    assert!(cols.iter().any(|c| c.id.as_ref() == "name" && c.locked));
                    assert_eq!(table_state.pagination.page_size, 50);
                    assert_eq!(table_state.filters.search_query, format!("q-{expected_id}"));
                }
            });
        });
    });
}

#[gpui::test]
fn test_copy_images_to_clipboard_writes_clipboard_and_emits_toast(cx: &mut gpui::TestAppContext) {
    use orbit_ui::OverlayWindowExt as _;

    let (window, view, _rx) = open_inline_edit_test_shell(cx);

    cx.update(|cx| {
        let _ = window.update(cx, |_, _window, cx| {
            view.update(cx, |shell, cx| {
                shell.copy_images_to_clipboard(&[], cx);
                assert!(shell.action_toast.current().is_none());
                assert!(cx.read_from_clipboard().is_none());

                shell.copy_images_to_clipboard(
                    &["nginx:1.25".to_string(), "busybox:1.36".to_string()],
                    cx,
                );
                let clipboard_text = cx
                    .read_from_clipboard()
                    .and_then(|item| item.text())
                    .unwrap_or_default();
                assert_eq!(clipboard_text, "nginx:1.25, busybox:1.36");

                let toast = shell
                    .action_toast
                    .current()
                    .expect("expected success toast");
                assert_eq!(toast.kind, ActionToastKind::Success);
                assert_eq!(toast.title, "Copied Image");
                assert_eq!(
                    toast.message,
                    "Copied nginx:1.25, busybox:1.36 to clipboard"
                );
            });
        });
    });

    cx.run_until_parked();

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            assert_eq!(window.toasts(cx).len(), 1);
        });
    });
}

#[gpui::test]
fn test_sync_window_notifications_routes_all_severities_to_gpui_kit_list(
    cx: &mut gpui::TestAppContext,
) {
    use orbit_ui::OverlayWindowExt as _;

    let (window, view, _rx) = open_inline_edit_test_shell(cx);

    cx.update(|cx| {
        let _ = window.update(cx, |_, _window, cx| {
            view.update(cx, |shell, cx| {
                shell.action_toast.show_success("Scaled", "Scaled to 3");
                shell.action_toast.show_error("Failed", "Forbidden");
                shell.action_toast.show_warning("Degraded", "Pod restarted");
                shell.action_toast.show_info("Copied", "Copied URL");
                cx.notify();
            });
        });
    });

    cx.run_until_parked();

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            assert_eq!(window.toasts(cx).len(), 4);
        });
    });
}

#[gpui::test]
fn test_disconnect_clears_active_action_toast_notifications(cx: &mut gpui::TestAppContext) {
    use orbit_ui::OverlayWindowExt as _;

    let (window, view, _rx) = open_inline_edit_test_shell(cx);

    cx.update(|cx| {
        let _ = window.update(cx, |_, _window, cx| {
            view.update(cx, |shell, cx| {
                shell.action_toast.show_success("Scaled", "Scaled to 3");
                cx.notify();
            });
        });
    });

    cx.run_until_parked();

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            assert_eq!(window.toasts(cx).len(), 1);
        });
        let _ = window.update(cx, |_, _window, cx| {
            view.update(cx, |shell, cx| {
                shell.action_toast.reset_for_disconnect();
                cx.notify();
            });
        });
    });

    cx.run_until_parked();
    cx.background_executor
        .advance_clock(std::time::Duration::from_millis(300));
    cx.run_until_parked();

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            assert!(window.toasts(cx).is_empty());
            view.update(cx, |shell, _cx| {
                assert!(shell.action_toast.current().is_none());
                assert!(!shell.action_toast.take_clear_requested());
            });
        });
    });
}

#[test]
fn test_dialog_layout_spec_matches_expected_widths_and_positioning() {
    use crate::shell::dialog::{ShellDialogLayoutSpec, dialog_layout_spec};
    assert_eq!(
        dialog_layout_spec(ActiveShellDialog::AddCluster),
        ShellDialogLayoutSpec {
            width_px: 640.0,
            centered: true,
            margin_top_px: None,
        }
    );
    assert_eq!(
        dialog_layout_spec(ActiveShellDialog::PortForward),
        ShellDialogLayoutSpec {
            width_px: 460.0,
            centered: true,
            margin_top_px: None,
        }
    );
    assert_eq!(
        dialog_layout_spec(ActiveShellDialog::PendingEditClose),
        ShellDialogLayoutSpec {
            width_px: 420.0,
            centered: true,
            margin_top_px: None,
        }
    );
    assert_eq!(
        dialog_layout_spec(ActiveShellDialog::WorkloadScale),
        ShellDialogLayoutSpec {
            width_px: 420.0,
            centered: true,
            margin_top_px: None,
        }
    );
    assert_eq!(
        dialog_layout_spec(ActiveShellDialog::WorkloadConfirm),
        ShellDialogLayoutSpec {
            width_px: 420.0,
            centered: true,
            margin_top_px: None,
        }
    );
    assert_eq!(
        dialog_layout_spec(ActiveShellDialog::StopAllPortForwards),
        ShellDialogLayoutSpec {
            width_px: 420.0,
            centered: true,
            margin_top_px: None,
        }
    );
    assert_eq!(
        dialog_layout_spec(ActiveShellDialog::CommandPalette),
        ShellDialogLayoutSpec {
            width_px: 560.0,
            centered: false,
            margin_top_px: Some(72.0),
        }
    );
}

#[gpui::test]
fn test_desired_active_dialog_priority_order(cx: &mut gpui::TestAppContext) {
    let (_window, view, _rx) = open_inline_edit_test_shell(cx);

    cx.update(|cx| {
        view.update(cx, |shell, _cx| {
            assert_eq!(shell.desired_active_dialog(), None);

            shell.command_palette.open();
            assert_eq!(
                shell.desired_active_dialog(),
                Some(ActiveShellDialog::CommandPalette)
            );

            shell
                .workload_action_modal
                .open_scale("test-ctx", "Deployment", "default", "web", 2);
            assert_eq!(
                shell.desired_active_dialog(),
                Some(ActiveShellDialog::WorkloadScale)
            );

            shell.workload_action_modal.open_confirm(
                "test-ctx",
                WorkloadActionKind::Delete,
                "Deployment",
                "default",
                "web",
            );
            assert_eq!(
                shell.desired_active_dialog(),
                Some(ActiveShellDialog::WorkloadConfirm)
            );

            shell.pending_stop_all_port_forwards =
                Some(build_stop_all_port_forwards_confirm_dialog("test-ctx", 2));
            assert_eq!(
                shell.desired_active_dialog(),
                Some(ActiveShellDialog::StopAllPortForwards)
            );

            shell.pending_edit_close = Some((
                views::edit::PendingCloseTabsAction::CloseSingle(WorkspaceTab::Edit(
                    EditTabTarget::new_edit("Deployment", Some("default".to_string()), "web"),
                )),
                ConfirmDialogState::new(crate::components::ConfirmDialogSpec {
                    cluster_name: "test-ctx".to_string(),
                    kind: "Deployment".to_string(),
                    namespace: "default".to_string(),
                    name: "web".to_string(),
                    title: "Discard Unsaved Changes".to_string(),
                    description: "Unsaved changes will be lost.".to_string(),
                    submit_label: "Discard".to_string(),
                    submitting_label: "Discarding...".to_string(),
                    icon: Icon::AlertTriangle,
                    destructive: true,
                    requires_typed_confirmation: false,
                }),
            ));
            assert_eq!(
                shell.desired_active_dialog(),
                Some(ActiveShellDialog::PendingEditClose)
            );

            shell.port_forward_modal = Some(PortForwardModalState::new_targeted(
                "test-ctx",
                "test-ctx",
                "default",
                "Service",
                "web",
                vec![80],
                vec![],
            ));
            assert_eq!(
                shell.desired_active_dialog(),
                Some(ActiveShellDialog::PortForward)
            );

            shell.add_cluster.open(&[]);
            assert_eq!(
                shell.desired_active_dialog(),
                Some(ActiveShellDialog::AddCluster)
            );
        });
    });
}

#[gpui::test]
fn test_command_palette_opens_in_gpui_kit_dialog_layer_and_dismisses_on_escape(
    cx: &mut gpui::TestAppContext,
) {
    use orbit_ui::OverlayWindowExt as _;
    use gpui::component::theme::Theme as KitTheme;

    let (window, view, _rx) = open_inline_edit_test_shell(cx);

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                view.update(cx, |shell, cx| {
                    shell.toggle_command_palette(window, cx);
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        let overlay_alpha = KitTheme::global(cx).overlay.a;
        assert!(
            overlay_alpha > 0.0 && overlay_alpha < 1.0,
            "Aurora dialog overlay scrim should be translucent, got alpha={overlay_alpha}"
        );
        window
            .update(cx, |_, window, cx| {
                assert!(
                    window.has_active_dialog(cx),
                    "Command Palette should mount in gpui-kit Root dialog layer"
                );
                let shell = view.read(cx);
                assert!(shell.command_palette.is_open);
                assert_eq!(
                    shell.mounted_dialog,
                    Some(ActiveShellDialog::CommandPalette)
                );
            })
            .expect("window update");
    });

    // Type query + navigate Down/Up inside the Dialog layer
    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                let mut key_p = gpui::Keystroke::parse("p").expect("keystroke");
                key_p.key_char = Some("p".to_string());
                window.dispatch_keystroke(key_p, cx);
                window.dispatch_keystroke(gpui::Keystroke::parse("down").expect("keystroke"), cx);
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        let shell = view.read(cx);
        assert_eq!(shell.command_palette.query, "p");
        assert_eq!(shell.command_palette.selected_index, 1);
    });

    // Escape dismisses both OrbitShell state and gpui-kit Dialog layer
    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                window.dispatch_keystroke(gpui::Keystroke::parse("escape").expect("keystroke"), cx);
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(!view.read(cx).command_palette.is_open);
                assert_eq!(view.read(cx).mounted_dialog, None);
                assert!(!window.has_active_dialog(cx));
            })
            .expect("window update");
    });
}

#[gpui::test]
fn test_command_palette_dialog_tab_and_shift_tab_switch_categories(
    cx: &mut gpui::TestAppContext,
) {
    use std::collections::HashMap;

    use gpui::Focusable as _;
    use crate::components::CommandPaletteCategory;
    use crate::state::apply_orbit_keybindings;

    let (window, view, _rx) = open_inline_edit_test_shell(cx);

    cx.update(|cx| {
        apply_orbit_keybindings(&HashMap::new(), cx);
        window
            .update(cx, |_, window, cx| {
                view.update(cx, |shell, cx| {
                    shell.toggle_command_palette(window, cx);
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                let mut key_p = gpui::Keystroke::parse("p").expect("keystroke");
                key_p.key_char = Some("p".to_string());
                window.dispatch_keystroke(key_p, cx);
                window.dispatch_keystroke(gpui::Keystroke::parse("tab").expect("keystroke"), cx);
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                let shell = view.read(cx);
                assert_eq!(shell.command_palette.query, "p");
                assert_eq!(
                    shell.command_palette.category_filter,
                    Some(CommandPaletteCategory::Resource)
                );
                assert!(
                    shell
                        .command_palette_input
                        .read(cx)
                        .focus_handle(cx)
                        .is_focused(window),
                    "command_palette_input should remain focused after Tab"
                );
                window.dispatch_keystroke(gpui::Keystroke::parse("tab").expect("keystroke"), cx);
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                let shell = view.read(cx);
                assert_eq!(shell.command_palette.query, "p");
                assert_eq!(
                    shell.command_palette.category_filter,
                    Some(CommandPaletteCategory::View)
                );
                assert!(
                    shell
                        .command_palette_input
                        .read(cx)
                        .focus_handle(cx)
                        .is_focused(window),
                    "command_palette_input should remain focused after second Tab"
                );
                window.dispatch_keystroke(
                    gpui::Keystroke::parse("shift-tab").expect("keystroke"),
                    cx,
                );
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                let shell = view.read(cx);
                assert_eq!(shell.command_palette.query, "p");
                assert_eq!(
                    shell.command_palette.category_filter,
                    Some(CommandPaletteCategory::Resource)
                );
                assert!(
                    shell
                        .command_palette_input
                        .read(cx)
                        .focus_handle(cx)
                        .is_focused(window),
                    "command_palette_input should remain focused after Shift-Tab"
                );
            })
            .expect("window update");
    });
}

#[gpui::test]
fn test_add_cluster_port_forward_workload_and_confirm_modals_mount_in_dialog_layer(
    cx: &mut gpui::TestAppContext,
) {
    use orbit_ui::OverlayWindowExt as _;

    let (window, view, mut rx) = open_inline_edit_test_shell(cx);

    // 1. AddCluster: opens in Dialog layer, submitting blocks Escape, non-submitting Escape closes
    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                view.update(cx, |shell, cx| {
                    shell.open_add_cluster_modal(window, cx);
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(window.has_active_dialog(cx));
                assert_eq!(
                    view.read(cx).mounted_dialog,
                    Some(ActiveShellDialog::AddCluster)
                );
                view.update(cx, |shell, _| {
                    shell.add_cluster.is_submitting = true;
                });
                window.dispatch_keystroke(gpui::Keystroke::parse("escape").expect("keystroke"), cx);
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(
                    view.read(cx).add_cluster.is_open,
                    "submitting AddCluster must block Escape dismissal"
                );
                assert!(window.has_active_dialog(cx));
                view.update(cx, |shell, _| {
                    shell.add_cluster.is_submitting = false;
                });
                window.dispatch_keystroke(gpui::Keystroke::parse("escape").expect("keystroke"), cx);
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(!view.read(cx).add_cluster.is_open);
                assert!(!window.has_active_dialog(cx));
            })
            .expect("window update");
    });

    // 2. PortForward: opens in Dialog layer, submitting blocks Escape, non-submitting Escape closes
    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                view.update(cx, |shell, cx| {
                    shell.open_port_forward_target_modal(
                        "default",
                        "Service",
                        "web",
                        vec![8080],
                        window,
                        cx,
                    );
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(window.has_active_dialog(cx));
                assert_eq!(
                    view.read(cx).mounted_dialog,
                    Some(ActiveShellDialog::PortForward)
                );
                view.update(cx, |shell, _| {
                    if let Some(modal) = &mut shell.port_forward_modal {
                        modal.submitting = true;
                    }
                });
                window.dispatch_keystroke(gpui::Keystroke::parse("escape").expect("keystroke"), cx);
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(
                    view.read(cx).port_forward_modal.is_some(),
                    "submitting PortForward must block Escape dismissal"
                );
                assert!(window.has_active_dialog(cx));
                view.update(cx, |shell, _| {
                    if let Some(modal) = &mut shell.port_forward_modal {
                        modal.submitting = false;
                    }
                });
                window.dispatch_keystroke(gpui::Keystroke::parse("escape").expect("keystroke"), cx);
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(view.read(cx).port_forward_modal.is_none());
                assert!(!window.has_active_dialog(cx));
            })
            .expect("window update");
    });

    // 3. WorkloadScale: opens in Dialog layer, submitting blocks Escape, non-submitting Escape closes
    cx.update(|cx| {
        window
            .update(cx, |_, _window, cx| {
                view.update(cx, |shell, cx| {
                    shell.workload_action_modal.open_scale(
                        "test-ctx",
                        "Deployment",
                        "default",
                        "web",
                        2,
                    );
                    cx.notify();
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(window.has_active_dialog(cx));
                assert_eq!(
                    view.read(cx).mounted_dialog,
                    Some(ActiveShellDialog::WorkloadScale)
                );
                view.update(cx, |shell, _| {
                    shell.workload_action_modal.set_submitting(true);
                });
                window.dispatch_keystroke(gpui::Keystroke::parse("escape").expect("keystroke"), cx);
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(
                    view.read(cx).workload_action_modal.is_open(),
                    "submitting WorkloadScale must block Escape dismissal"
                );
                assert!(window.has_active_dialog(cx));
                view.update(cx, |shell, _| {
                    shell.workload_action_modal.set_submitting(false);
                });
                window.dispatch_keystroke(gpui::Keystroke::parse("escape").expect("keystroke"), cx);
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(!view.read(cx).workload_action_modal.is_open());
                assert!(!window.has_active_dialog(cx));
            })
            .expect("window update");
    });

    // 3b. WorkloadConfirm (Delete Node): opens via AlertDialog, backdrop click does NOT dismiss,
    // typed confirmation blocks Enter until exact match, Escape dismisses when not submitting
    cx.update(|cx| {
        window
            .update(cx, |_, _window, cx| {
                view.update(cx, |shell, cx| {
                    shell.workload_action_modal.open_confirm(
                        "test-ctx",
                        WorkloadActionKind::Delete,
                        "Node",
                        "",
                        "worker-1",
                    );
                    cx.notify();
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(window.has_active_dialog(cx));
                assert_eq!(
                    view.read(cx).mounted_dialog,
                    Some(ActiveShellDialog::WorkloadConfirm)
                );
                // Backdrop click outside the centered AlertDialog must NOT dismiss it
                let backdrop_point = gpui::point(gpui::px(8.0), gpui::px(8.0));
                window.dispatch_event(
                    gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
                        position: backdrop_point,
                        button: MouseButton::Left,
                        modifiers: gpui::Modifiers::default(),
                        click_count: 1,
                        first_mouse: false,
                    }),
                    cx,
                );
                window.dispatch_event(
                    gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
                        position: backdrop_point,
                        button: MouseButton::Left,
                        modifiers: gpui::Modifiers::default(),
                        click_count: 1,
                    }),
                    cx,
                );
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(
                    view.read(cx).workload_action_modal.is_open(),
                    "AlertDialog must ignore backdrop clicks"
                );
                assert!(window.has_active_dialog(cx));
                // Enter before typing resource name must NOT submit
                window.dispatch_keystroke(gpui::Keystroke::parse("enter").expect("keystroke"), cx);
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(
                    view.read(cx).workload_action_modal.is_open(),
                    "Enter must be blocked until typed confirmation matches"
                );
                window.dispatch_keystroke(gpui::Keystroke::parse("escape").expect("keystroke"), cx);
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(!view.read(cx).workload_action_modal.is_open());
                assert!(!window.has_active_dialog(cx));
            })
            .expect("window update");
    });

    // 4. PendingEditClose confirm dialog: opens in AlertDialog layer and Escape dismisses
    cx.update(|cx| {
        window
            .update(cx, |_, _window, cx| {
                view.update(cx, |shell, cx| {
                    shell.pending_edit_close = Some((
                        views::edit::PendingCloseTabsAction::CloseSingle(WorkspaceTab::Edit(
                            EditTabTarget::new_edit(
                                "Deployment",
                                Some("default".to_string()),
                                "web",
                            ),
                        )),
                        ConfirmDialogState::new(crate::components::ConfirmDialogSpec {
                            cluster_name: "test-ctx".to_string(),
                            kind: "Deployment".to_string(),
                            namespace: "default".to_string(),
                            name: "web".to_string(),
                            title: "Discard Unsaved Changes".to_string(),
                            description: "Unsaved changes will be lost.".to_string(),
                            submit_label: "Discard".to_string(),
                            submitting_label: "Discarding...".to_string(),
                            icon: Icon::AlertTriangle,
                            destructive: true,
                            requires_typed_confirmation: false,
                        }),
                    ));
                    cx.notify();
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(window.has_active_dialog(cx));
                assert_eq!(
                    view.read(cx).mounted_dialog,
                    Some(ActiveShellDialog::PendingEditClose)
                );
                window.dispatch_keystroke(gpui::Keystroke::parse("escape").expect("keystroke"), cx);
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(view.read(cx).pending_edit_close.is_none());
                assert!(!window.has_active_dialog(cx));
            })
            .expect("window update");
    });

    // 5. StopAllPortForwards: opens AlertDialog, Escape cancels without stopping, Enter confirms
    while rx.try_recv().is_ok() {}
    cx.update(|cx| {
        window
            .update(cx, |_, _window, cx| {
                view.update(cx, |shell, cx| {
                    shell.resources.port_forwards.port_forwards =
                        vec![orbit_core::kubernetes::port_forward::PersistedPortForward {
                            id: "default/Service/web:8080:80".to_string(),
                            cluster_id: "test-ctx".to_string(),
                            namespace: "default".to_string(),
                            kind: "Service".to_string(),
                            name: "web".to_string(),
                            local_port: 8080,
                            remote_port: 80,
                        }];
                    shell.request_stop_all_port_forwards(cx);
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(window.has_active_dialog(cx));
                assert_eq!(
                    view.read(cx).mounted_dialog,
                    Some(ActiveShellDialog::StopAllPortForwards)
                );
                window.dispatch_keystroke(gpui::Keystroke::parse("escape").expect("keystroke"), cx);
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(view.read(cx).pending_stop_all_port_forwards.is_none());
                assert!(!window.has_active_dialog(cx));
                assert!(
                    rx.try_recv().is_err(),
                    "Escape must cancel StopAllPortForwards without dispatching command"
                );
                view.update(cx, |shell, cx| {
                    shell.request_stop_all_port_forwards(cx);
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(window.has_active_dialog(cx));
                assert_eq!(
                    view.read(cx).mounted_dialog,
                    Some(ActiveShellDialog::StopAllPortForwards)
                );
                window.dispatch_keystroke(gpui::Keystroke::parse("enter").expect("keystroke"), cx);
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(view.read(cx).pending_stop_all_port_forwards.is_none());
                assert!(!window.has_active_dialog(cx));
            })
            .expect("window update");
    });

    let mut dispatched_stop_all = false;
    while let Ok(cmd) = rx.try_recv() {
        if matches!(cmd, ClusterBridgeCommand::StopAllPortForwards { .. }) {
            dispatched_stop_all = true;
        }
    }
    assert!(
        dispatched_stop_all,
        "Enter on StopAllPortForwards AlertDialog must dispatch StopAllPortForwards"
    );
}

#[test]
fn test_is_alert_dialog_classifies_critical_dialogs() {
    use crate::shell::dialog::is_alert_dialog;

    assert!(is_alert_dialog(ActiveShellDialog::WorkloadConfirm));
    assert!(is_alert_dialog(ActiveShellDialog::PendingEditClose));
    assert!(is_alert_dialog(ActiveShellDialog::StopAllPortForwards));

    assert!(!is_alert_dialog(ActiveShellDialog::WorkloadScale));
    assert!(!is_alert_dialog(ActiveShellDialog::AddCluster));
    assert!(!is_alert_dialog(ActiveShellDialog::PortForward));
    assert!(!is_alert_dialog(ActiveShellDialog::CommandPalette));
}

#[gpui::test]
fn test_command_palette_add_cluster_action_transitions_cleanly_between_dialogs(
    cx: &mut gpui::TestAppContext,
) {
    use orbit_ui::OverlayWindowExt as _;

    let (window, view, _rx) = open_inline_edit_test_shell(cx);

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                view.update(cx, |shell, cx| {
                    shell.toggle_command_palette(window, cx);
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(window.has_active_dialog(cx));
                assert_eq!(
                    view.read(cx).mounted_dialog,
                    Some(ActiveShellDialog::CommandPalette)
                );
                view.update(cx, |shell, cx| {
                    shell.execute_command_palette_action(
                        CommandPaletteAction::AddCluster,
                        window,
                        cx,
                    );
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                let shell = view.read(cx);
                assert!(!shell.command_palette.is_open);
                assert!(shell.add_cluster.is_open);
                assert_eq!(shell.mounted_dialog, Some(ActiveShellDialog::AddCluster));
                assert!(
                    window.has_active_dialog(cx),
                    "AddCluster dialog must remain mounted in dialog_layer after transitioning from CommandPalette"
                );
            })
            .expect("window update");
    });
}

#[test]
fn test_startup_config_runs_migration_before_load() {
    let guard = orbit_core::config::TestConfigDirGuard::new("gpui_startup_migration");
    let legacy_store = guard
        .temp_dir
        .join("legacy_tauri")
        .join(orbit_core::migration::LEGACY_TAURI_STORE_FILENAME);
    std::fs::create_dir_all(legacy_store.parent().expect("legacy parent")).expect("create dir");
    std::fs::write(
        &legacy_store,
        serde_json::json!({
            "orbit_appearance_preferences": serde_json::json!({
                "themeMode": "light",
                "accentColor": "emerald",
                "uiStyle": "paper"
            }).to_string()
        })
        .to_string(),
    )
    .expect("write legacy store");

    let paths = orbit_core::migration::MigrationPaths {
        config_dir: guard.temp_dir.clone(),
        legacy_tauri_store: Some(legacy_store),
    };

    let bundle = initialize_startup_config_with_paths(&paths);
    let config = bundle.config;
    assert_eq!(config.theme_mode(), "light");
    assert_eq!(config.accent_color(), "emerald");
    assert_eq!(config.ui_style(), "paper");
}

#[test]
fn test_startup_config_bundle_exposes_marker_on_first_and_subsequent_launches() {
    let guard = orbit_core::config::TestConfigDirGuard::new("gpui_startup_bundle_marker");
    let legacy_store = guard
        .temp_dir
        .join("legacy_tauri")
        .join(orbit_core::migration::LEGACY_TAURI_STORE_FILENAME);
    std::fs::create_dir_all(legacy_store.parent().expect("legacy parent")).expect("create dir");
    std::fs::write(
        &legacy_store,
        serde_json::json!({
            "orbit_theme_preference": "light"
        })
        .to_string(),
    )
    .expect("write legacy store");

    let paths = orbit_core::migration::MigrationPaths {
        config_dir: guard.temp_dir.clone(),
        legacy_tauri_store: Some(legacy_store),
    };

    let first = initialize_startup_config_with_paths(&paths);
    let first_marker = first
        .migration_marker
        .expect("first launch exposes Completed marker");
    assert!(first_marker.legacy_store_found);
    assert!(first_marker.has_legacy_migration_activity());

    let second = load_startup_config_from_dir(&guard.temp_dir);
    assert_eq!(second.migration_marker, Some(first_marker));
    assert_eq!(second.config.theme_mode(), "light");
}

#[gpui::test]
fn test_migration_welcome_shell_lifecycle_and_close_dismissal(cx: &mut gpui::TestAppContext) {
    let config = OrbitConfig::default();
    let initial_theme = OrbitTheme::from_config(&config, gpui::WindowAppearance::Dark);
    let options = OrbitShell::window_options_for_theme(
        gpui::Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            gpui::size(px(1280.0), px(800.0)),
        ),
        &initial_theme,
    );
    let config_for_window = config.clone();

    let (_window, view) = cx
        .update(|cx| {
            gpui::init(cx);
            gpui::open_window(options, cx, move |window, cx| {
                let resolved_theme =
                    OrbitTheme::from_config(&config_for_window, window.appearance());
                apply_theme(resolved_theme, window, cx);
                cx.new(|cx| OrbitShell::new_for_test(&config_for_window, window, cx))
            })
        })
        .expect("failed to open OrbitShell test window");

    let marker = orbit_core::migration::MigrationMarker {
        schema_version: orbit_core::migration::CURRENT_MIGRATION_SCHEMA_VERSION,
        migrated_at: "2026-01-01T00:00:00Z".to_string(),
        legacy_store_found: true,
        migrated_keys: vec!["themeMode".to_string()],
        reconciled_kubeconfigs: 0,
        warnings: Vec::new(),
    };

    view.update(cx, |shell, cx| {
        let (cmd_tx, mut cmd_rx) = tokio::sync::mpsc::unbounded_channel();
        shell.command_tx = cmd_tx;

        let mut dismissed_cfg = OrbitConfig::default();
        dismissed_cfg
            .set_banner_dismissed(crate::state::NATIVE_MIGRATION_WELCOME_ID)
            .expect("dismiss banner");
        shell.configure_migration_welcome(Some(marker.clone()), &dismissed_cfg);
        assert!(!shell.migration_welcome.is_open());

        // Disconnected dock close path dismisses welcome tab and dispatches DismissBanner.
        shell.configure_migration_welcome(Some(marker.clone()), &OrbitConfig::default());
        assert!(shell.migration_welcome.is_open());
        shell.close_tab(WorkspaceTab::MigrationWelcome, cx);
        assert!(!shell.migration_welcome.is_open());
        assert!(shell.migration_welcome.is_dismissed());
        assert!(matches!(
            cmd_rx.try_recv(),
            Ok(ClusterBridgeCommand::DismissBanner { ref banner_id })
                if banner_id == crate::state::NATIVE_MIGRATION_WELCOME_ID
        ));

        // Connected tab close path also dismisses welcome tab and removes it from tabs.
        shell.configure_migration_welcome(Some(marker.clone()), &OrbitConfig::default());
        assert!(shell.migration_welcome.is_open());

        shell.tabs.activate_cluster("prod");
        shell.tabs.open_tab(WorkspaceTab::MigrationWelcome);
        assert!(
            shell
                .tabs
                .open_tabs()
                .contains(&WorkspaceTab::MigrationWelcome)
        );

        shell.execute_close_tabs_action(
            crate::views::edit::PendingCloseTabsAction::CloseSingle(
                WorkspaceTab::MigrationWelcome,
            ),
            cx,
        );
        assert!(!shell.migration_welcome.is_open());
        assert!(shell.migration_welcome.is_dismissed());
        assert!(
            !shell
                .tabs
                .open_tabs()
                .contains(&WorkspaceTab::MigrationWelcome)
        );
        assert!(matches!(
            cmd_rx.try_recv(),
            Ok(ClusterBridgeCommand::DismissBanner { ref banner_id })
                if banner_id == crate::state::NATIVE_MIGRATION_WELCOME_ID
        ));
    });
}

#[gpui::test]
fn test_whats_new_startup_dismiss_and_reopen_lifecycle(cx: &mut gpui::TestAppContext) {
    let config = OrbitConfig::default();
    let initial_theme = OrbitTheme::from_config(&config, gpui::WindowAppearance::Dark);
    let options = OrbitShell::window_options_for_theme(
        gpui::Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            gpui::size(px(1280.0), px(800.0)),
        ),
        &initial_theme,
    );
    let config_for_window = config.clone();

    let (_window, view) = cx
        .update(|cx| {
            gpui::init(cx);
            gpui::open_window(options, cx, move |window, cx| {
                let resolved_theme =
                    OrbitTheme::from_config(&config_for_window, window.appearance());
                apply_theme(resolved_theme, window, cx);
                cx.new(|cx| OrbitShell::new_for_test(&config_for_window, window, cx))
            })
        })
        .expect("failed to open OrbitShell test window");

    view.update(cx, |shell, cx| {
        let (cmd_tx, mut cmd_rx) = tokio::sync::mpsc::unbounded_channel();
        shell.command_tx = cmd_tx;

        // Fresh install: does not open tab, silently stamps lastSeenVersion.
        shell.configure_whats_new("0.21.0", &OrbitConfig::default());
        assert!(!shell.whats_new.is_open());
        assert!(matches!(
            cmd_rx.try_recv(),
            Ok(ClusterBridgeCommand::SetLastSeenVersion { ref version }) if version == "0.21.0"
        ));

        // Upgrade from previous version: opens tab and dispatches FetchReleaseNotes.
        let mut upgraded_cfg = OrbitConfig::default();
        upgraded_cfg.set_last_seen_version_in_memory("0.20.3");
        shell.configure_whats_new("0.21.0", &upgraded_cfg);
        assert!(shell.whats_new.is_open());
        assert!(
            shell
                .tabs
                .open_tabs()
                .contains(&WorkspaceTab::WhatsNew("0.21.0".to_string()))
        );
        assert!(matches!(
            cmd_rx.try_recv(),
            Ok(ClusterBridgeCommand::FetchReleaseNotes {
                request_seq: 1,
                ref current_version,
                ref previous_version,
            }) if current_version == "0.21.0" && previous_version.as_deref() == Some("0.20.3")
        ));

        // Closing via dock removal dismisses tab and persists lastSeenVersion once.
        shell.close_tab(WorkspaceTab::WhatsNew("0.21.0".to_string()), cx);
        assert!(!shell.whats_new.is_open());
        assert!(matches!(
            cmd_rx.try_recv(),
            Ok(ClusterBridgeCommand::SetLastSeenVersion { ref version }) if version == "0.21.0"
        ));

        // Manual reopen reopens the tab and triggers a fresh fetch when still Loading/Idle.
        shell.open_whats_new_tab(cx);
        assert!(shell.whats_new.is_open());
        assert!(
            shell
                .tabs
                .open_tabs()
                .contains(&WorkspaceTab::WhatsNew("0.21.0".to_string()))
        );
        assert!(matches!(
            cmd_rx.try_recv(),
            Ok(ClusterBridgeCommand::FetchReleaseNotes {
                request_seq: 2,
                ref current_version,
                ..
            }) if current_version == "0.21.0"
        ));
    });
}

#[gpui::test]
fn test_workload_add_button_wiring_disables_without_cluster_and_opens_create_tab_with_namespace(
    cx: &mut gpui::TestAppContext,
) {
    let config = OrbitConfig::default();
    let initial_theme = OrbitTheme::from_config(&config, gpui::WindowAppearance::Dark);
    let options = OrbitShell::window_options_for_theme(
        gpui::Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            gpui::size(px(1280.0), px(800.0)),
        ),
        &initial_theme,
    );
    let config_for_window = config.clone();

    let (window, view) = cx
        .update(|cx| {
            gpui::init(cx);
            gpui::open_window(options, cx, move |window, cx| {
                let resolved_theme =
                    OrbitTheme::from_config(&config_for_window, window.appearance());
                apply_theme(resolved_theme, window, cx);
                cx.new(|cx| OrbitShell::new_for_test(&config_for_window, window, cx))
            })
        })
        .expect("failed to open OrbitShell test window");

    let workloads: [(WorkspaceView, &'static str); 7] = [
        (WorkspaceView::Pods, "Pod"),
        (WorkspaceView::Deployments, "Deployment"),
        (WorkspaceView::StatefulSets, "StatefulSet"),
        (WorkspaceView::DaemonSets, "DaemonSet"),
        (WorkspaceView::ReplicaSets, "ReplicaSet"),
        (WorkspaceView::Jobs, "Job"),
        (WorkspaceView::CronJobs, "CronJob"),
    ];

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                // Disconnected: all 7 workload views return None (button disabled)
                view.update(cx, |shell, cx| {
                    for (ws_view, kind) in workloads {
                        assert!(
                            shell.workload_add_callback(ws_view, kind, cx).is_none(),
                            "{kind} add callback must be None when no active cluster is connected"
                        );
                    }
                    // Connect active cluster and select a single namespace on Deployments
                    shell.state.active_cluster_id = Some("prod".to_string());
                    shell.tabs.activate_cluster("prod");
                    let _ = shell.resources.namespaces.begin_load_for_cluster("prod");
                    let _ = shell
                        .resources
                        .namespaces
                        .toggle_namespace_for_view(WorkspaceView::Deployments, "staging");
                });

                // Connected: trigger each of the 7 workload callbacks
                for (ws_view, kind) in workloads {
                    let cb = view
                        .update(cx, |shell, cx| {
                            shell.workload_add_callback(ws_view, kind, cx)
                        })
                        .unwrap_or_else(|| {
                            panic!("{kind} add callback should be Some when connected")
                        });
                    cb(window, cx);

                    let expected_ns = if ws_view == WorkspaceView::Deployments {
                        "staging"
                    } else {
                        "default"
                    };
                    let expected_target = crate::navigation::EditTabTarget::new_create(
                        kind,
                        Some(expected_ns.to_string()),
                    );
                    let shell = view.read(cx);
                    assert_eq!(
                        shell.tabs.active_tab(),
                        Some(WorkspaceTab::Edit(expected_target.clone())),
                        "clicking Add on {kind} should open its Create tab"
                    );
                    let entry = shell
                        .edit_tabs
                        .get(&expected_target)
                        .unwrap_or_else(|| panic!("expected Create entry for {kind}"));
                    assert!(entry.session.is_create());
                    assert_eq!(
                        entry.session.create_namespace.as_deref(),
                        Some(expected_ns),
                        "expected prefilled namespace '{expected_ns}' for {kind}"
                    );
                }
            })
            .expect("window update");
    });
}

#[gpui::test]
fn test_create_tab_namespace_select_initializes_and_syncs_with_cluster_namespaces(
    cx: &mut gpui::TestAppContext,
) {
    use orbit_core::kubernetes::edit_forms::EditMode;
    use orbit_core::kubernetes::models::NamespaceInfo;

    let make_ns = |name: &str| NamespaceInfo {
        name: name.to_string(),
        status: "Active".to_string(),
        is_system: false,
        age: "1d".to_string(),
        labels: Default::default(),
        annotations: Default::default(),
        uid: format!("uid-{name}"),
        created: String::new(),
    };

    cx.update(|cx| {
        gpui::component::init(cx);
    });
    let config = OrbitConfig::default();
    let config_for_window = config.clone();
    let (view, cx) = cx.add_window_view(move |window, cx| {
        let resolved_theme = OrbitTheme::from_config(&config_for_window, window.appearance());
        apply_theme(resolved_theme, window, cx);
        OrbitShell::new_for_test(&config_for_window, window, cx)
    });

    let ns_select = cx.update(|window, cx| {
        let deploy_target =
            crate::navigation::EditTabTarget::new_create("Deployment", Some("staging".into()));
        view.update(cx, |shell, cx| {
            shell.resources.namespaces.namespaces = vec![
                make_ns("default"),
                make_ns("prod"),
                make_ns("staging"),
            ];
            shell.resources.namespaces.data_revision = 1;
            shell.open_create_tab("Deployment", Some("staging"), cx);
            shell.ensure_edit_tab_entities(&deploy_target, window, cx);

            let ent = shell
                .edit_tabs
                .get(&deploy_target)
                .and_then(|e| e.entities.as_ref())
                .expect("entities initialized");
            assert!(
                !ent.form_inputs.contains_key("create:namespace"),
                "create:namespace must not be created as a text InputState"
            );
            let ns_select = ent
                .create_namespace_select
                .as_ref()
                .expect("namespaced create tab must create namespace SelectState");
            assert_eq!(
                ns_select.read(cx).selected_value().map(|s| s.as_ref()),
                Some("staging")
            );

            // YAML edit changes namespace to "qa" -> Form syncs selected value
            let entry = shell.edit_tabs.get_mut(&deploy_target).expect("deploy tab");
            entry
                .session
                .switch_mode(EditMode::Yaml)
                .expect("Form -> YAML");
            let edited = entry
                .session
                .yaml_content
                .replace("namespace: staging", "namespace: qa");
            entry.session.update_yaml_from_editor(edited);
            entry
                .session
                .switch_mode(EditMode::Form)
                .expect("YAML -> Form");
            shell.ensure_edit_tab_entities(&deploy_target, window, cx);

            let ent = shell
                .edit_tabs
                .get(&deploy_target)
                .and_then(|e| e.entities.as_ref())
                .expect("entities after YAML switch");
            let ns_select = ent
                .create_namespace_select
                .as_ref()
                .expect("namespace SelectState after YAML switch");
            assert_eq!(
                ns_select.read(cx).selected_value().map(|s| s.as_ref()),
                Some("qa")
            );

            // Live namespace watch update adds "canary" -> preserves "qa" selection
            shell.resources.namespaces.namespaces.push(make_ns("canary"));
            shell.resources.namespaces.data_revision = 2;
            shell.ensure_edit_tab_entities(&deploy_target, window, cx);

            let ent = shell
                .edit_tabs
                .get(&deploy_target)
                .and_then(|e| e.entities.as_ref())
                .expect("entities after watch update");
            let ns_select = ent
                .create_namespace_select
                .as_ref()
                .expect("namespace SelectState after watch update");
            assert_eq!(
                ns_select.read(cx).selected_value().map(|s| s.as_ref()),
                Some("qa")
            );
            ns_select.update(cx, |select, cx| {
                select.set_selected_value(&gpui::SharedString::from("canary"), window, cx);
            });
            assert_eq!(
                ns_select.read(cx).selected_value().map(|s| s.as_ref()),
                Some("canary"),
                "newly added namespace 'canary' must be selectable after watch update"
            );

            // Cluster-scoped kind must not create namespace SelectState
            let sc_target =
                crate::navigation::EditTabTarget::new_create("StorageClass", None);
            shell.open_create_tab("StorageClass", None, cx);
            shell.ensure_edit_tab_entities(&sc_target, window, cx);
            let sc_ent = shell
                .edit_tabs
                .get(&sc_target)
                .and_then(|e| e.entities.as_ref())
                .expect("storage class entities initialized");
            assert!(
                sc_ent.create_namespace_select.is_none(),
                "cluster-scoped create tab must not create namespace SelectState"
            );

            // Clearing metadata.namespace in YAML mode clears SelectState selection
            let entry = shell.edit_tabs.get_mut(&deploy_target).expect("deploy tab");
            entry
                .session
                .switch_mode(EditMode::Yaml)
                .expect("Form -> YAML for clear");
            let cleared = entry
                .session
                .yaml_content
                .replace("namespace: qa", "namespace: ''");
            entry.session.update_yaml_from_editor(cleared);
            entry
                .session
                .switch_mode(EditMode::Form)
                .expect("YAML -> Form after clear");
            shell.ensure_edit_tab_entities(&deploy_target, window, cx);
            let ent = shell
                .edit_tabs
                .get(&deploy_target)
                .and_then(|e| e.entities.as_ref())
                .expect("entities after clear");
            let ns_select = ent
                .create_namespace_select
                .as_ref()
                .expect("namespace SelectState after clear")
                .clone();
            assert_eq!(
                ns_select.read(cx).selected_value(),
                None,
                "clearing namespace in YAML mode must clear SelectState selection"
            );
            ns_select
        })
    });

    // Emitting SelectEvent::Confirm outside view.update delivers to the shell subscription
    let deploy_target =
        crate::navigation::EditTabTarget::new_create("Deployment", Some("staging".into()));
    cx.update(|_, cx| {
        ns_select.update(cx, |_, cx| {
            cx.emit(orbit_ui::SelectEvent::Confirm(Some(
                gpui::SharedString::from("canary"),
            )));
        });
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let shell = view.read(cx);
        let entry = shell.edit_tabs.get(&deploy_target).expect("deploy tab");
        assert_eq!(entry.session.create_namespace.as_deref(), Some("canary"));
        assert_eq!(
            entry
                .entities
                .as_ref()
                .and_then(|e| e.synced_create_namespace.as_deref()),
            Some("canary")
        );
    });
}

#[test]
fn test_startup_timer_records_phases_and_first_frame_idempotently() {
    let mut timer = StartupTimer::start_with_stderr(false);
    let s1 = timer.mark(StartupPhase::LoadStartupConfig);
    let s2 = timer.mark(StartupPhase::GpuiInit);
    let s3 = timer.mark(StartupPhase::RegisterLucideFont);
    let s4 = timer.mark(StartupPhase::OpenWindow);
    let s5 = timer.mark(StartupPhase::OrbitShellNew);

    assert!(s2.elapsed_since_start >= s1.elapsed_since_start);
    assert!(s3.elapsed_since_start >= s2.elapsed_since_start);
    assert!(s4.elapsed_since_start >= s3.elapsed_since_start);
    assert!(s5.elapsed_since_start >= s4.elapsed_since_start);

    let first = timer
        .mark_first_frame_once()
        .expect("first frame must be recorded once");
    assert_eq!(first.phase, StartupPhase::FirstFrame);
    assert!(first.elapsed_since_start >= s5.elapsed_since_start);
    assert!(
        timer.mark_first_frame_once().is_none(),
        "second mark_first_frame_once must be a no-op"
    );
    assert_eq!(timer.samples().len(), 6);

    let summary = timer.format_summary();
    for phase in [
        StartupPhase::LoadStartupConfig,
        StartupPhase::GpuiInit,
        StartupPhase::RegisterLucideFont,
        StartupPhase::OpenWindow,
        StartupPhase::OrbitShellNew,
        StartupPhase::FirstFrame,
    ] {
        assert!(
            summary.contains(phase.as_str()),
            "summary must contain phase {}: {summary}",
            phase.as_str()
        );
    }
}

#[test]
fn test_initialize_startup_config_fast_path_when_already_migrated() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temp_root = std::env::temp_dir().join(format!(
        "orbit_gpui_startup_fast_path_{}_{}",
        std::process::id(),
        unique
    ));
    let config_dir = temp_root.join("orbit");
    std::fs::create_dir_all(&config_dir).expect("create config dir");

    let marker_path = config_dir.join(orbit_core::migration::MIGRATION_MARKER_FILENAME);
    let marker_raw = r#"{"schemaVersion":1}"#;
    std::fs::write(&marker_path, marker_raw).expect("write migration marker");

    std::fs::write(
        config_dir.join("config.json"),
        r#"{"themeMode":"light","accentColor":"amber"}"#,
    )
    .expect("write config.json");

    let paths = orbit_core::migration::MigrationPaths {
        config_dir: config_dir.clone(),
        legacy_tauri_store: None,
    };

    let config = initialize_startup_config_with_paths(&paths).config;
    assert_eq!(config.theme_mode(), "light");
    assert_eq!(config.accent_color(), "amber");
    assert_eq!(
        std::fs::read_to_string(&marker_path).expect("read migration marker"),
        marker_raw
    );

    let _ = std::fs::remove_dir_all(&temp_root);
}

#[gpui::test]
fn test_yaml_language_config_registers_lazily_once_per_app_and_preserves_highlighting(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(|cx| {
        gpui::init(cx);
        assert!(
            views::edit::ensure_yaml_language_config_registered(cx),
            "first registration must register YAML language config"
        );
        assert!(
            !views::edit::ensure_yaml_language_config_registered(cx),
            "subsequent registration in the same App must be a no-op"
        );
        assert!(
            gpui::component::highlighter::LanguageRegistry::singleton()
                .language("yaml")
                .is_some_and(|cfg| cfg.language.is_some()),
            "YAML syntax highlighting must remain registered"
        );
    });
}

#[test]
fn test_main_does_not_eagerly_register_yaml_language_config() {
    let main_src = include_str!("../main.rs");
    assert!(
        !main_src.contains("register_yaml_language_config"),
        "main.rs must not eagerly register YAML language config before window open"
    );
}

#[gpui::test]
fn test_orbit_shell_records_first_frame_once_and_preserves_theme_and_lucide_font(
    cx: &mut gpui::TestAppContext,
) {
    let mut config = OrbitConfig::default();
    config.update_theme_mode("light");

    cx.update(|cx| {
        gpui::init(cx);
        assert!(
            crate::icons::register_lucide_font(cx).is_ok(),
            "Lucide icon font must register cleanly"
        );
    });

    let config_for_window = config.clone();
    let (view, cx) = cx.add_window_view(move |window, cx| {
        let mut timer = StartupTimer::start_with_stderr(false);
        timer.mark(StartupPhase::OpenWindow);
        let resolved_theme = OrbitTheme::from_config(&config_for_window, window.appearance());
        apply_theme(resolved_theme, window, cx);
        let mut shell = OrbitShell::new_for_test(&config_for_window, window, cx);
        shell.startup_timer = Some(timer);
        shell
    });

    cx.refresh().expect("initial frame render");

    cx.update(|_window, cx| {
        assert!(
            view.read(cx).startup_timer.is_none(),
            "startup_timer must be consumed on first frame render"
        );
        let active_theme = OrbitTheme::get(cx);
        assert_eq!(active_theme.mode, ThemeMode::Light);
        assert!(!active_theme.is_dark);
    });
}

#[test]
fn test_deferred_bridge_channels_buffer_commands_before_thread_spawn() {
    let (bridge, mut endpoints) = crate::bridge::create_cluster_bridge_channels();
    bridge
        .command_tx
        .send(ClusterBridgeCommand::LoadContexts)
        .expect("sending command before thread spawn must succeed");

    let received = endpoints
        .command_rx
        .try_recv()
        .expect("buffered command must be available for deferred worker");
    assert!(matches!(received, ClusterBridgeCommand::LoadContexts));
}

#[gpui::test]
fn test_gpui_sidebar_renders_groups_badges_and_toggles_collapse(cx: &mut gpui::TestAppContext) {
    let mut config = OrbitConfig::default();
    config.update_theme_mode("dark");

    cx.update(|cx| {
        gpui::init(cx);
        assert!(crate::icons::register_lucide_font(cx).is_ok());
    });

    let config_for_window = config.clone();
    let (view, cx) = cx.add_window_view(move |window, cx| {
        let resolved_theme = OrbitTheme::from_config(&config_for_window, window.appearance());
        apply_theme(resolved_theme, window, cx);
        OrbitShell::new_for_test(&config_for_window, window, cx)
    });

    cx.refresh().expect("initial expanded dark render");

    cx.update(|window, cx| {
        view.update(cx, |shell, cx| {
            assert!(!shell.sidebar.is_collapsed);
            shell.select_workspace_view(WorkspaceView::Pods, cx);
            assert_eq!(shell.sidebar.active_view, WorkspaceView::Pods);
            assert_eq!(shell.sidebar.active_category, SidebarCategory::Workloads);

            shell.resources.pods.status = crate::state::PodsLoadStatus::Loaded;
            assert_eq!(
                shell
                    .resources
                    .sidebar_badge_count(WorkspaceView::Pods, true),
                Some(0)
            );

            shell.sidebar.toggle_collapse();
            assert!(shell.sidebar.is_collapsed);
            shell.select_theme_preset(crate::theme::ThemePreset::Light, window, cx);
            cx.notify();
        });
    });

    cx.refresh().expect("collapsed light render");
}

#[gpui::test]
fn test_orbit_ui_copy_button_click_writes_clipboard_and_invokes_on_copied(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::test::TestWindowExt as _;
    use orbit_ui::{ButtonSize, CopyButton};
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    struct ClipboardHarness {
        copied: Rc<RefCell<Vec<String>>>,
        lazy_calls: Rc<Cell<usize>>,
    }

    impl gpui::Render for ClipboardHarness {
        fn render(
            &mut self,
            _window: &mut Window,
            _cx: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            let copied_static = Rc::clone(&self.copied);
            let copied_lazy = Rc::clone(&self.copied);
            let lazy_calls = Rc::clone(&self.lazy_calls);

            div()
                .size_full()
                .flex()
                .flex_col()
                .items_start()
                .child(
                    div().h(px(32.0)).flex().items_center().child(
                        CopyButton::new("test-clipboard-static")
                            .value("api-deployment")
                            .label("Copy Name")
                            .size(ButtonSize::Sm)
                            .on_copied(move |value, _window, _cx| {
                                copied_static.borrow_mut().push(value.to_string());
                            }),
                    ),
                )
                .child(
                    div().h(px(32.0)).flex().items_center().child(
                        CopyButton::new("test-clipboard-lazy")
                            .label("Copy Logs")
                            .size(ButtonSize::Sm)
                            .value_fn(move |_window, _cx| {
                                lazy_calls.set(lazy_calls.get() + 1);
                                SharedString::from("lazy-log-line")
                            })
                            .on_copied(move |value, _window, _cx| {
                                copied_lazy.borrow_mut().push(value.to_string());
                            }),
                    ),
                )
        }
    }

    let copied = Rc::new(RefCell::new(Vec::new()));
    let lazy_calls = Rc::new(Cell::new(0usize));
    let copied_for_view = Rc::clone(&copied);
    let lazy_for_view = Rc::clone(&lazy_calls);

    let opened = cx.update(|cx| {
        gpui::init(cx);
        let theme = OrbitTheme::resolve(
            ThemeMode::Dark,
            UiStyle::Flat,
            AccentColor::Blue,
            SemanticColorsPreference::default(),
            gpui::WindowAppearance::Dark,
        );
        crate::theme::kit_bridge::sync_kit_theme(&theme, cx);
        crate::theme::ui_bridge::sync_ui_theme(&theme, cx);
        gpui::open_window(gpui::WindowOptions::default(), cx, |_window, cx| {
            cx.new(|_| ClipboardHarness {
                copied: copied_for_view,
                lazy_calls: lazy_for_view,
            })
        })
    });
    let Ok((window, _view)) = opened else {
        panic!("failed to open ClipboardHarness window");
    };

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                window.render_frame(cx);
            })
            .expect("initial render");
    });

    // Lazy value_fn must not run during render.
    assert_eq!(lazy_calls.get(), 0);

    let click_at = |cx: &mut gpui::TestAppContext, pos: gpui::Point<gpui::Pixels>| {
        cx.update(|cx| {
            window
                .update(cx, |_, window, cx| {
                    window.dispatch_event(
                        gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
                            position: pos,
                            button: MouseButton::Left,
                            modifiers: gpui::Modifiers::default(),
                            click_count: 1,
                            first_mouse: false,
                        }),
                        cx,
                    );
                    window.dispatch_event(
                        gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
                            position: pos,
                            button: MouseButton::Left,
                            modifiers: gpui::Modifiers::default(),
                            click_count: 1,
                        }),
                        cx,
                    );
                })
                .expect("dispatch click");
        });
        cx.run_until_parked();
    };

    click_at(cx, gpui::point(px(20.0), px(16.0)));
    cx.update(|cx| {
        assert_eq!(
            cx.read_from_clipboard().and_then(|item| item.text()),
            Some("api-deployment".to_string())
        );
    });
    assert_eq!(*copied.borrow(), vec!["api-deployment".to_string()]);
    assert_eq!(lazy_calls.get(), 0);

    click_at(cx, gpui::point(px(20.0), px(48.0)));
    cx.update(|cx| {
        assert_eq!(
            cx.read_from_clipboard().and_then(|item| item.text()),
            Some("lazy-log-line".to_string())
        );
    });
    assert_eq!(lazy_calls.get(), 1);
    assert_eq!(
        *copied.borrow(),
        vec!["api-deployment".to_string(), "lazy-log-line".to_string()]
    );
}

#[test]
fn test_dialog_layout_spec_includes_settings() {
    use crate::shell::dialog::{ShellDialogLayoutSpec, dialog_layout_spec, is_alert_dialog};
    assert_eq!(
        dialog_layout_spec(ActiveShellDialog::Settings),
        ShellDialogLayoutSpec {
            width_px: 1280.0,
            centered: true,
            margin_top_px: None,
        }
    );
    assert!(!is_alert_dialog(ActiveShellDialog::Settings));
}

#[gpui::test]
fn test_open_and_close_settings_dialog_preserves_active_view_and_tabs(
    cx: &mut gpui::TestAppContext,
) {
    let (window, view, _rx) = open_inline_edit_test_shell(cx);

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                view.update(cx, |shell, cx| {
                    shell.select_workspace_view(WorkspaceView::Pods, cx);
                    let tabs_before = shell.tabs.open_tabs().to_vec();
                    let active_tab_before = shell.tabs.active_tab();
                    assert_eq!(shell.sidebar.active_view, WorkspaceView::Pods);

                    shell.open_settings_dialog(window, cx);
                    assert!(shell.settings_open);
                    assert_eq!(
                        shell.desired_active_dialog(),
                        Some(ActiveShellDialog::Settings)
                    );
                    assert_eq!(shell.sidebar.active_view, WorkspaceView::Pods);
                    assert_eq!(shell.tabs.open_tabs(), tabs_before.as_slice());
                    assert_eq!(shell.tabs.active_tab(), active_tab_before);

                    shell.close_settings_dialog(window, cx);
                    assert!(!shell.settings_open);
                    assert_eq!(shell.desired_active_dialog(), None);
                    assert_eq!(shell.sidebar.active_view, WorkspaceView::Pods);
                    assert_eq!(shell.tabs.open_tabs(), tabs_before.as_slice());
                    assert_eq!(shell.tabs.active_tab(), active_tab_before);
                });
            })
            .expect("window update");
    });
}

#[gpui::test]
fn test_command_palette_open_settings_mounts_settings_dialog_without_changing_view(
    cx: &mut gpui::TestAppContext,
) {
    let (window, view, _rx) = open_inline_edit_test_shell(cx);

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                view.update(cx, |shell, cx| {
                    shell.select_workspace_view(WorkspaceView::Deployments, cx);
                    shell.toggle_command_palette(window, cx);
                    assert!(shell.command_palette.is_open);

                    shell.execute_command_palette_action(
                        crate::components::CommandPaletteAction::OpenSettings,
                        window,
                        cx,
                    );
                    assert!(!shell.command_palette.is_open);
                    assert!(shell.settings_open);
                    assert_eq!(
                        shell.desired_active_dialog(),
                        Some(ActiveShellDialog::Settings)
                    );
                    assert_eq!(shell.sidebar.active_view, WorkspaceView::Deployments);
                });
            })
            .expect("window update");
    });
}

#[gpui::test]
fn test_settings_dialog_dismiss_on_escape_and_close_restores_focus(
    cx: &mut gpui::TestAppContext,
) {
    use orbit_ui::OverlayWindowExt as _;

    let (window, view, _rx) = open_inline_edit_test_shell(cx);

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                view.update(cx, |shell, cx| {
                    assert!(shell.can_dismiss_dialog(ActiveShellDialog::Settings));
                    shell.open_settings_dialog(window, cx);
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(
                    window.has_active_dialog(cx),
                    "Settings dialog should mount in gpui-kit Root dialog layer"
                );
                let shell = view.read(cx);
                assert!(shell.settings_open);
                assert_eq!(shell.mounted_dialog, Some(ActiveShellDialog::Settings));
            })
            .expect("window update");
    });

    // Dismiss via Escape keystroke
    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                window.dispatch_keystroke(
                    gpui::Keystroke::parse("escape").expect("keystroke"),
                    cx,
                );
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(
                    !window.has_active_dialog(cx),
                    "Escape should dismiss Settings dialog from gpui-kit Root"
                );
                let shell = view.read(cx);
                assert!(!shell.settings_open);
                assert_eq!(shell.mounted_dialog, None);
                assert!(
                    shell.focus_handle.is_focused(window),
                    "Closing Settings dialog should restore focus to OrbitShell::focus_handle"
                );
            })
            .expect("window update");
    });
}

#[gpui::test]
fn test_settings_whats_new_closes_dialog_and_allows_reopen(cx: &mut gpui::TestAppContext) {
    use orbit_ui::OverlayWindowExt as _;

    let (window, view, _rx) = open_inline_edit_test_shell(cx);

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                view.update(cx, |shell, cx| {
                    shell.open_settings_dialog(window, cx);
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(window.has_active_dialog(cx));
                view.update(cx, |shell, cx| {
                    shell.close_settings_dialog(window, cx);
                    shell.open_whats_new_tab(cx);
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(!window.has_active_dialog(cx));
                let shell = view.read(cx);
                assert!(!shell.settings_open);
                assert_eq!(shell.mounted_dialog, None);
            })
            .expect("window update");
    });

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                view.update(cx, |shell, cx| {
                    shell.open_settings_dialog(window, cx);
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(
                    window.has_active_dialog(cx),
                    "Settings dialog should reopen after navigating to What's New"
                );
                let shell = view.read(cx);
                assert!(shell.settings_open);
                assert_eq!(shell.mounted_dialog, Some(ActiveShellDialog::Settings));
            })
            .expect("window update");
    });
}

#[gpui::test]
fn test_sync_window_dialog_self_heals_after_external_close_dialog(cx: &mut gpui::TestAppContext) {
    use orbit_ui::OverlayWindowExt as _;

    let (window, view, _rx) = open_inline_edit_test_shell(cx);

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                view.update(cx, |shell, cx| {
                    shell.open_settings_dialog(window, cx);
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(window.has_active_dialog(cx));
                // Simulate an external close_dialog bypass that does not invoke on_cancel/on_close.
                window.close_dialog(cx);
                assert!(!window.has_active_dialog(cx));
                view.update(cx, |shell, cx| {
                    shell.sync_window_dialog(window, cx);
                    assert!(
                        !shell.settings_open,
                        "sync_window_dialog should clear settings_open after external close"
                    );
                    assert_eq!(
                        shell.mounted_dialog, None,
                        "sync_window_dialog should clear mounted_dialog after external close"
                    );
                });
            })
            .expect("window update");
    });

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                view.update(cx, |shell, cx| {
                    shell.open_settings_dialog(window, cx);
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(
                    window.has_active_dialog(cx),
                    "Settings dialog should reopen after desync self-heal"
                );
                let shell = view.read(cx);
                assert!(shell.settings_open);
                assert_eq!(shell.mounted_dialog, Some(ActiveShellDialog::Settings));
            })
            .expect("window update");
    });
}

#[gpui::test]
fn test_sync_window_dialog_ignores_missing_window_dialog_while_mount_pending(
    cx: &mut gpui::TestAppContext,
) {
    use orbit_ui::OverlayWindowExt as _;

    let (window, view, _rx) = open_inline_edit_test_shell(cx);

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                view.update(cx, |shell, cx| {
                    shell.open_settings_dialog(window, cx);
                    shell.sync_window_dialog(window, cx);
                    // Before the deferred open runs, the window has no active dialog yet.
                    assert!(!window.has_active_dialog(cx));
                    shell.sync_window_dialog(window, cx);
                    assert!(
                        shell.settings_open,
                        "Pending deferred dialog mount must not be cleared before flush"
                    );
                    assert_eq!(
                        shell.mounted_dialog,
                        Some(ActiveShellDialog::Settings),
                        "Pending mounted_dialog must remain intact until deferred open runs"
                    );
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(
                    window.has_active_dialog(cx),
                    "Deferred Settings dialog should mount cleanly after flush"
                );
                let shell = view.read(cx);
                assert!(shell.settings_open);
                assert_eq!(shell.mounted_dialog, Some(ActiveShellDialog::Settings));
            })
            .expect("window update");
    });
}

#[gpui::test]
fn test_sync_window_sheet_opens_swaps_and_closes_all_three_drawers(
    cx: &mut gpui::TestAppContext,
) {
    use crate::shell::sheet::ActiveShellSheet;
    use orbit_ui::OverlayWindowExt as _;

    let (window, view, _rx) = open_inline_edit_test_shell(cx);

    // 1. Open Notifications drawer -> Sheet mounts in window sheet_layer
    cx.update(|cx| {
        window
            .update(cx, |_, _window, cx| {
                view.update(cx, |shell, cx| {
                    shell.toggle_shell_drawer(ActiveShellDrawer::Notifications, cx);
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(window.has_active_sheet(cx));
                assert_eq!(
                    view.read(cx).mounted_sheet,
                    Some(ActiveShellSheet::Notifications)
                );
            })
            .expect("window update");
    });

    // 2. Swap to UserProfile drawer -> Sheet swaps cleanly
    cx.update(|cx| {
        window
            .update(cx, |_, _window, cx| {
                view.update(cx, |shell, cx| {
                    shell.toggle_shell_drawer(ActiveShellDrawer::UserProfile, cx);
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(window.has_active_sheet(cx));
                assert_eq!(
                    view.read(cx).mounted_sheet,
                    Some(ActiveShellSheet::UserProfile)
                );
            })
            .expect("window update");
    });

    // 3. Swap to ResourceDetail drawer -> closes active_shell_drawer and swaps Sheet
    cx.update(|cx| {
        window
            .update(cx, |_, _window, cx| {
                view.update(cx, |shell, cx| {
                    shell.open_resource_drawer(
                        ResourceDrawerTarget::Pod {
                            name: "api-0".to_string(),
                            namespace: "default".to_string(),
                        },
                        ResourceDrawerTabId::Overview,
                        cx,
                    );
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(window.has_active_sheet(cx));
                let shell = view.read(cx);
                assert_eq!(shell.mounted_sheet, Some(ActiveShellSheet::ResourceDetail));
                assert_eq!(shell.active_shell_drawer, ActiveShellDrawer::None);
                assert!(shell.drawer.is_open);
            })
            .expect("window update");
    });

    // 4. Close ResourceDetail -> Sheet closes cleanly
    cx.update(|cx| {
        window
            .update(cx, |_, _window, cx| {
                view.update(cx, |shell, cx| {
                    shell.drawer.close();
                    cx.notify();
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(!window.has_active_sheet(cx));
                assert_eq!(view.read(cx).mounted_sheet, None);
            })
            .expect("window update");
    });
}

#[gpui::test]
fn test_sheet_on_close_clears_orbit_drawer_state_and_stops_resize(
    cx: &mut gpui::TestAppContext,
) {
    use crate::shell::sheet::ActiveShellSheet;
    use orbit_ui::OverlayWindowExt as _;

    let (window, view, _rx) = open_inline_edit_test_shell(cx);

    cx.update(|cx| {
        window
            .update(cx, |_, _window, cx| {
                view.update(cx, |shell, cx| {
                    shell.open_resource_drawer(
                        ResourceDrawerTarget::Pod {
                            name: "web-0".to_string(),
                            namespace: "default".to_string(),
                        },
                        ResourceDrawerTabId::Overview,
                        cx,
                    );
                    shell.drawer.start_resize();
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(window.has_active_sheet(cx));
                assert_eq!(
                    view.read(cx).mounted_sheet,
                    Some(ActiveShellSheet::ResourceDetail)
                );
                assert!(view.read(cx).drawer.is_resizing);
                window.dispatch_action(Box::new(orbit_ui::CancelOverlay), cx);
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(!window.has_active_sheet(cx));
                let shell = view.read(cx);
                assert!(!shell.drawer.is_open);
                assert!(!shell.drawer.is_resizing);
                assert_eq!(shell.mounted_sheet, None);
            })
            .expect("window update");
    });
}

#[gpui::test]
fn test_confirm_dialog_typed_confirmation_allows_selecting_and_copying_name(
    cx: &mut gpui::TestAppContext,
) {
    use crate::components::confirm_dialog::{ConfirmDialogCallbacks, render_confirm_dialog};
    use gpui::base::TextSelection;
    use gpui::component::Root;
    use std::rc::Rc;

    struct ConfirmDialogHarness {
        state: ConfirmDialogState,
        typed_input: gpui::Entity<orbit_ui::InputState>,
        theme: OrbitTheme,
    }

    impl gpui::Render for ConfirmDialogHarness {
        fn render(
            &mut self,
            _window: &mut Window,
            _cx: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            let callbacks = ConfirmDialogCallbacks {
                on_close: Rc::new(|_, _| {}),
                on_submit: Rc::new(|_, _| {}),
            };
            div()
                .debug_selector(|| "confirm-dialog-harness".into())
                .w(px(520.0))
                .h(px(360.0))
                .bg(self.theme.surface.bg_card)
                .child(render_confirm_dialog(
                    &self.state,
                    Some(&self.typed_input),
                    &self.theme,
                    &callbacks,
                ))
        }
    }

    let resource_name = "my_test_ns-1";
    let theme = OrbitTheme::resolve(
        ThemeMode::Dark,
        UiStyle::Flat,
        AccentColor::Blue,
        SemanticColorsPreference::default(),
        gpui::WindowAppearance::Dark,
    );

    cx.update(|cx| {
        gpui::init(cx);
        crate::theme::kit_bridge::sync_kit_theme(&theme, cx);
    });

    let (root, visual_cx) = cx.add_window_view(move |window, cx| {
        let typed_input = cx.new(|cx| orbit_ui::InputState::new(window, cx));
        let state = ConfirmDialogState::new(crate::components::ConfirmDialogSpec {
            cluster_name: "rancher-desktop".to_string(),
            kind: "Namespace".to_string(),
            namespace: String::new(),
            name: resource_name.to_string(),
            title: "Delete Namespace".to_string(),
            description: "Permanently deletes this cluster-scoped resource.".to_string(),
            submit_label: "Delete Namespace".to_string(),
            submitting_label: "Deleting...".to_string(),
            icon: Icon::Trash2,
            destructive: true,
            requires_typed_confirmation: true,
        });
        let content = cx.new(|_| ConfirmDialogHarness {
            state,
            typed_input,
            theme: theme.clone(),
        });
        Root::new(content, window, cx)
    });
    let harness = root.read_with(visual_cx, |root, _| {
        root.view()
            .clone()
            .downcast::<ConfirmDialogHarness>()
            .expect("ConfirmDialogHarness")
    });

    // Draw once to initialize keyed TextViewState entities, let async markdown
    // parse settle, then draw again so parsed runs register with TextSelection.
    visual_cx.run_until_parked();
    visual_cx.update(|window, cx| {
        let _ = window.draw(cx);
    });
    visual_cx.run_until_parked();
    visual_cx.update(|window, cx| {
        let _ = window.draw(cx);
    });

    let target_bounds = visual_cx.debug_bounds("confirm-dialog-target-name-wrap");
    let prompt_bounds = visual_cx.debug_bounds("confirm-dialog-typed-prompt-wrap");
    let bounds = visual_cx
        .debug_bounds("confirm-dialog-harness")
        .expect("confirm-dialog-harness bounds");

    let drag_across = |cx: &mut gpui::VisualTestContext, b: Bounds<gpui::Pixels>| -> String {
        let from = gpui::point(b.left() + px(2.0), b.center().y);
        let to = gpui::point(b.right() - px(2.0), b.center().y);
        cx.simulate_mouse_down(from, MouseButton::Left, gpui::Modifiers::default());
        cx.simulate_mouse_move(to, Some(MouseButton::Left), gpui::Modifiers::default());
        cx.simulate_mouse_up(to, MouseButton::Left, gpui::Modifiers::default());
        cx.update(|window, cx| {
            let text = TextSelection::selected_text(window, cx);
            if !text.is_empty() {
                window.dispatch_keystroke(gpui::Keystroke::parse("ctrl-c").expect("ctrl-c"), cx);
            }
            text
        })
    };

    let tb = target_bounds.expect("target wrapper bounds");
    let pb = prompt_bounds.expect("prompt wrapper bounds");
    let target_selected = drag_across(visual_cx, tb);
    let target_clipboard = visual_cx.update(|_, cx| {
        cx.read_from_clipboard().and_then(|item| item.text())
    });
    let prompt_selected = drag_across(visual_cx, pb);
    let prompt_clipboard = visual_cx.update(|_, cx| {
        cx.read_from_clipboard().and_then(|item| item.text())
    });

    assert_eq!(
        target_selected.trim(),
        resource_name,
        "target_bounds={tb:?}; prompt_bounds={pb:?}; harness={bounds:?}; target_clipboard={target_clipboard:?}; prompt_selected={prompt_selected:?}; prompt_clipboard={prompt_clipboard:?}"
    );
    assert!(!target_selected.contains('\\'));
    assert_eq!(
        target_clipboard.as_deref().map(str::trim),
        Some(resource_name)
    );

    let expected_prompt = format!("Type {resource_name} to confirm deletion:");
    assert_eq!(prompt_selected.trim(), expected_prompt);
    assert!(!prompt_selected.contains('\\'));
    assert_eq!(
        prompt_clipboard.as_deref().map(str::trim),
        Some(expected_prompt.as_str())
    );

    // Pasting the copied target name satisfies typed confirmation & enables submit.
    visual_cx.update(|_window, cx| {
        harness.update(cx, |h, _| {
            assert!(!h.state.can_submit());
            h.state
                .set_typed_confirmation(target_clipboard.expect("copied target name"));
            assert!(h.state.is_typed_match());
            assert!(h.state.can_submit());
        });
    });
}

#[gpui::test]
fn test_edit_cluster_modal_mounts_in_dialog_layer_and_blocks_dismiss_while_submitting(
    cx: &mut gpui::TestAppContext,
) {
    use orbit_ui::OverlayWindowExt as _;

    let (window, view, _rx) = open_inline_edit_test_shell(cx);

    cx.update(|cx| {
        view.update(cx, |shell, _| {
            shell.state.clusters = vec![orbit_core::kubernetes::models::ClusterInfo {
                id: "prod-ctx".to_string(),
                name: "prod-ctx".to_string(),
                status: "healthy".to_string(),
                alias: Some("Prod Primary".to_string()),
                tags: vec!["prod".to_string()],
                color: Some("#3b82f6".to_string()),
                description: None,
                server_url: Some("https://prod.example.com:6443".to_string()),
                safe_mode: false,
            }];
            shell.state.active_cluster_id = Some("prod-ctx".to_string());
        });
    });

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                view.update(cx, |shell, cx| {
                    shell.open_edit_cluster_modal("prod-ctx", window, cx);
                });
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                assert!(window.has_active_dialog(cx));
                assert_eq!(
                    view.read(cx).desired_active_dialog(),
                    Some(ActiveShellDialog::EditCluster)
                );
                assert_eq!(
                    view.read(cx).mounted_dialog,
                    Some(ActiveShellDialog::EditCluster)
                );
                view.update(cx, |shell, _| {
                    shell.edit_cluster.is_submitting = true;
                });
                assert!(!view.read(cx).can_dismiss_dialog(ActiveShellDialog::EditCluster));
                window.dispatch_keystroke(gpui::Keystroke::parse("escape").expect("keystroke"), cx);
            })
            .expect("window update");
    });
    cx.run_until_parked();

    cx.update(|cx| {
        window
            .update(cx, |_, _window, cx| {
                assert!(
                    view.read(cx).edit_cluster.is_open,
                    "submitting EditCluster must block Escape dismissal"
                );
                view.update(cx, |shell, _| {
                    shell.edit_cluster.is_submitting = false;
                    let outcome = orbit_core::kubernetes::kubeconfig_import::UpdateClusterOutcome {
                        cluster_id: "prod-ctx".to_string(),
                        clusters: vec![orbit_core::kubernetes::models::ClusterInfo {
                            id: "prod-ctx".to_string(),
                            name: "prod-ctx".to_string(),
                            status: "healthy".to_string(),
                            alias: Some("Prod Renamed".to_string()),
                            tags: vec!["tier-1".to_string()],
                            color: Some("#10b981".to_string()),
                            description: Some("Renamed".to_string()),
                            server_url: Some("https://prod.example.com:6443".to_string()),
                            safe_mode: true,
                        }],
                        reconnected: false,
                        switch_outcome: None,
                        profile: None,
                    };
                    let event = ClusterBridgeEvent::ClusterUpdated(outcome);
                    apply_edit_cluster_modal_event(&mut shell.edit_cluster, &event);
                    let _ = apply_cluster_event_with_tabs(
                        &mut shell.state,
                        &mut shell.sidebar,
                        &mut shell.resources,
                        &mut shell.tabs,
                        event,
                    );
                });
                assert!(!view.read(cx).edit_cluster.is_open);
                assert_eq!(
                    view.read(cx).state.clusters[0].alias.as_deref(),
                    Some("Prod Renamed")
                );
                assert!(view.read(cx).state.clusters[0].safe_mode);
            })
            .expect("window update");
    });
}

#[gpui::test]
fn test_profile_drawer_and_settings_clusters_expose_edit_cluster_callbacks(
    cx: &mut gpui::TestAppContext,
) {
    let (window, view, _rx) = open_inline_edit_test_shell(cx);

    cx.update(|cx| {
        view.update(cx, |shell, _| {
            shell.state.clusters = vec![orbit_core::kubernetes::models::ClusterInfo {
                id: "dev-ctx".to_string(),
                name: "dev-ctx".to_string(),
                status: "offline".to_string(),
                alias: Some("Dev".to_string()),
                tags: vec!["dev".to_string()],
                color: Some("#8b5cf6".to_string()),
                description: None,
                server_url: Some("https://dev.example.com:6443".to_string()),
                safe_mode: false,
            }];
        });
    });

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                view.update(cx, |shell, cx| {
                    shell.active_shell_drawer = crate::components::ActiveShellDrawer::UserProfile;
                    let rendered = shell.render_shell_drawer_overlay(1280.0, cx);
                    assert!(rendered.is_some());
                    shell.open_edit_cluster_modal("dev-ctx", window, cx);
                    assert!(shell.edit_cluster.is_open);
                    assert_eq!(shell.edit_cluster.cluster_id, "dev-ctx");
                });
            })
            .expect("window update");
    });
}

#[gpui::test]
fn test_kit_table_renders_empty_and_loading_states_via_delegate(cx: &mut gpui::TestAppContext) {
    struct TestJobsHost {
        state: crate::state::JobsState,
        namespaces: crate::state::NamespaceFilterState,
        theme: OrbitTheme,
    }
    impl Render for TestJobsHost {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            views::jobs::render_jobs_view(
                &self.state,
                &self.namespaces,
                None,
                &self.theme,
                |_, _, _, _| {},
                |_, _, _, _, _| {},
                |_, _, _, _, _| {},
                |_, _, _, _, _| {},
                |_, _| {},
                None,
                None,
            )
        }
    }

    let config = OrbitConfig::default();
    let initial_theme = OrbitTheme::from_config(&config, WindowAppearance::Dark);
    let options = OrbitShell::window_options_for_theme(
        gpui::Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            gpui::size(px(1200.0), px(720.0)),
        ),
        &initial_theme,
    );
    let theme_for_window = initial_theme.clone();

    let opened = cx.update(|cx| {
        gpui::init(cx);
        orbit_ui::init(cx);
        gpui::open_window(options, cx, move |window, cx| {
            let mut state = crate::state::JobsState::new();
            state.status = crate::state::JobsLoadStatus::Loading;
            state.table.loading = true;
            state.table.empty_message = "No jobs found in cluster.".into();
            let delegate = crate::components::data_table::OrbitTableDelegate::new(
                Vec::new(),
                0,
                0,
                std::rc::Rc::new(|_| String::new()),
                std::rc::Rc::new(|_, _, _| div().into_any_element()),
                &state.table,
                theme_for_window.clone(),
            );
            let kit_table = cx.new(|cx| {
                gpui::component::table::TableState::new(delegate, window, cx)
                    .col_movable(false)
                    .col_selectable(false)
            });
            state.table.kit_table = Some(kit_table);
            apply_theme(theme_for_window.clone(), window, cx);
            cx.new(|_| TestJobsHost {
                state,
                namespaces: crate::state::NamespaceFilterState::default(),
                theme: theme_for_window,
            })
        })
    });
    let Ok((window, view)) = opened else {
        panic!("failed to open TestJobsHost test window");
    };

    let jobs_entity = cx.update(|cx| {
        view.read(cx)
            .state
            .table
            .kit_table
            .clone()
            .expect("jobs kit_table should be created")
    });

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                let _ = window.draw(cx);
            })
            .expect("window draw");
        use gpui::component::table::TableDelegate as _;
        let delegate = jobs_entity.read(cx).delegate();
        assert!(delegate.loading(cx));
        assert_eq!(delegate.empty_message.as_ref(), "No jobs found in this cluster.");
    });

    cx.update(|cx| {
        view.update(cx, |host, cx| {
            host.state.status = crate::state::JobsLoadStatus::Loaded;
            host.state.table.loading = false;
            cx.notify();
        });
        window
            .update(cx, |_, window, cx| {
                let _ = window.draw(cx);
            })
            .expect("window draw");
        use gpui::component::table::TableDelegate as _;
        let delegate = jobs_entity.read(cx).delegate();
        assert!(!delegate.loading(cx));
        assert_eq!(delegate.row_count, 0);
        assert_eq!(delegate.empty_message.as_ref(), "No jobs found in this cluster.");
    });
}

#[gpui::test]
fn test_custom_resource_tab_initializes_kit_table_and_handles_column_changes(
    cx: &mut gpui::TestAppContext,
) {
    let config = OrbitConfig::default();
    let initial_theme = OrbitTheme::from_config(&config, WindowAppearance::Dark);
    let options = OrbitShell::window_options_for_theme(
        gpui::Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            gpui::size(px(1200.0), px(720.0)),
        ),
        &initial_theme,
    );
    let config_for_window = config.clone();

    let opened = cx.update(|cx| {
        gpui::init(cx);
        orbit_ui::init(cx);
        gpui::open_window(options, cx, move |window, cx| {
            let resolved_theme = OrbitTheme::from_config(&config_for_window, window.appearance());
            apply_theme(resolved_theme, window, cx);
            cx.new(|cx| OrbitShell::new_for_test(&config_for_window, window, cx))
        })
    });
    let Ok((window, view)) = opened else {
        panic!("failed to open OrbitShell test window");
    };

    cx.update(|cx| {
        window
            .update(cx, |_, window, cx| {
                view.update(cx, |shell, cx| {
                    shell.ensure_kit_table_for_custom_resource(&initial_theme, window, cx);
                    let first_id = shell
                        .resources
                        .dynamic_resources
                        .table
                        .kit_table
                        .as_ref()
                        .expect("custom resource kit_table should be created")
                        .entity_id();
                    let sub_count_first = shell.table_subscriptions.len();

                    shell.ensure_kit_table_for_custom_resource(&initial_theme, window, cx);
                    let second_id = shell
                        .resources
                        .dynamic_resources
                        .table
                        .kit_table
                        .as_ref()
                        .expect("custom resource kit_table should remain present")
                        .entity_id();
                    assert_eq!(first_id, second_id);
                    assert_eq!(shell.table_subscriptions.len(), sub_count_first);
                });
            })
            .expect("window update");
    });
}

#[gpui::test]
fn test_exemplar_table_mut_covers_all_resource_views_with_locked_name_column(
    cx: &mut gpui::TestAppContext,
) {
    let config = OrbitConfig::default();
    let initial_theme = OrbitTheme::from_config(&config, WindowAppearance::Dark);
    let options = OrbitShell::window_options_for_theme(
        gpui::Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            gpui::size(px(1200.0), px(720.0)),
        ),
        &initial_theme,
    );
    let config_for_window = config.clone();

    let opened = cx.update(|cx| {
        gpui::init(cx);
        orbit_ui::init(cx);
        gpui::open_window(options, cx, move |window, cx| {
            let resolved_theme = OrbitTheme::from_config(&config_for_window, window.appearance());
            apply_theme(resolved_theme, window, cx);
            cx.new(|cx| OrbitShell::new_for_test(&config_for_window, window, cx))
        })
    });
    let Ok((_window, view)) = opened else {
        panic!("failed to open OrbitShell test window");
    };

    let all_resource_views = [
        WorkspaceView::Pods,
        WorkspaceView::Deployments,
        WorkspaceView::DaemonSets,
        WorkspaceView::StatefulSets,
        WorkspaceView::ReplicaSets,
        WorkspaceView::Jobs,
        WorkspaceView::CronJobs,
        WorkspaceView::Hpas,
        WorkspaceView::Nodes,
        WorkspaceView::Services,
        WorkspaceView::Events,
        WorkspaceView::Ingresses,
        WorkspaceView::ConfigMaps,
        WorkspaceView::Secrets,
        WorkspaceView::PersistentVolumes,
        WorkspaceView::PersistentVolumeClaims,
        WorkspaceView::StorageClasses,
        WorkspaceView::NetworkPolicies,
        WorkspaceView::PodSecurity,
        WorkspaceView::SecurityOverview,
        WorkspaceView::AdmissionWebhooks,
        WorkspaceView::Namespaces,
        WorkspaceView::ResourceQuotas,
        WorkspaceView::CustomResourceDefinitions,
        WorkspaceView::PortForward,
    ];

    cx.update(|cx| {
        view.update(cx, |shell, _| {
            for view in all_resource_views {
                let Some((table_id, _table, cols)) = shell.exemplar_table_mut(view) else {
                    panic!("{view:?} must be registered in exemplar_table_mut");
                };
                assert!(
                    !cols.is_empty(),
                    "{view:?} ({table_id}) must define at least one column"
                );
                let primary_id = if view == WorkspaceView::Events {
                    "reason"
                } else {
                    "name"
                };
                let primary_col = cols
                    .iter()
                    .find(|c| c.id.as_ref() == primary_id)
                    .unwrap_or_else(|| {
                        panic!("{view:?} ({table_id}) must define a {primary_id} column")
                    });
                assert!(
                    primary_col.locked,
                    "{view:?} ({table_id}) {primary_id} column must be locked"
                );
            }
        });
    });
}

fn synthetic_test_bmp(width: u32, height: u32, bgra: [u8; 4]) -> Vec<u8> {
    let pixel_bytes = (width * height * 4) as usize;
    let file_size = (54 + pixel_bytes) as u32;
    let mut out = Vec::with_capacity(file_size as usize);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&file_size.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(width as i32).to_le_bytes());
    out.extend_from_slice(&(-(height as i32)).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(pixel_bytes as u32).to_le_bytes());
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    for _ in 0..(width * height) {
        out.extend_from_slice(&bgra);
    }
    out
}

#[gpui::test]
fn test_orbit_shell_syncs_orbit_ui_theme_and_switches_glass_backdrop_modes(
    cx: &mut gpui::TestAppContext,
) {
    use crate::theme::ThemePreset;
    use gpui::test::TestWindowExt as _;

    let config = OrbitConfig::default();
    let initial_theme = OrbitTheme::from_config(&config, WindowAppearance::Dark);
    let options = OrbitShell::window_options_for_theme(
        gpui::Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            gpui::size(px(1200.0), px(720.0)),
        ),
        &initial_theme,
    );
    let config_for_window = config.clone();

    let opened = cx.update(|cx| {
        gpui::init(cx);
        orbit_ui::init(cx);
        gpui::open_window(options, cx, move |window, cx| {
            let resolved_theme = OrbitTheme::from_config(&config_for_window, window.appearance());
            apply_theme(resolved_theme, window, cx);
            cx.new(|cx| OrbitShell::new_for_test(&config_for_window, window, cx))
        })
    });
    let Ok((window_handle, shell_view)) = opened else {
        panic!("failed to open OrbitShell test window");
    };

    // Initial state: Smooth Glass Live backdrop synced to orbit_ui::OrbitTheme.
    cx.update(|cx| {
        let orbit = OrbitTheme::get(cx);
        let ui = orbit_ui::OrbitTheme::get(cx);
        assert_eq!(orbit.glass_background, orbit_ui::GlassBackgroundMode::Live);
        assert_eq!(ui.is_dark, orbit.is_dark);
        assert_eq!(ui.surface.bg_app, orbit.surface.bg_app);
        assert_eq!(ui.accent.accent, orbit.accent.accent);
        assert_eq!(
            ui.glass_config,
            crate::theme::default_smooth_glass_config()
        );
    });

    // Switch Solid -> Live -> Wallpaper (no image fallback -> MicaAltBackdrop).
    let custom_glass = orbit_ui::GlassConfig {
        tint: 0.35,
        shadows: 0.50,
        round_corners: 0.60,
        border: orbit_ui::GlassBorderStyle::Normal,
    };
    let _ = window_handle.update(cx, |_, window, cx| {
        shell_view.update(cx, |shell, cx| {
            shell.set_wallpaper_backdrop_for_test(None);
            shell.set_glass_config(custom_glass, window, cx);
            shell.set_glass_background(orbit_ui::GlassBackgroundMode::Live, window, cx);
            assert_eq!(
                shell.applied_glass_background,
                Some(orbit_ui::GlassBackgroundMode::Live)
            );
            assert_eq!(orbit_ui::OrbitTheme::get(cx).glass_config, custom_glass);

            shell.set_glass_background(orbit_ui::GlassBackgroundMode::Wallpaper, window, cx);
            assert_eq!(
                shell.applied_glass_background,
                Some(orbit_ui::GlassBackgroundMode::Wallpaper)
            );
        });
        window.render_frame(cx);
    });

    // Inject a decoded WallpaperBackdrop image and verify Wallpaper mode uses opaque OS window +
    // renders the in-app blurred wallpaper & tint layers, and preserves settings across preset switch.
    let bmp = synthetic_test_bmp(8, 8, [220, 120, 40, 255]);
    let backdrop = cx.read(|cx| orbit_ui::build_wallpaper_backdrop_from_bytes(&bmp, cx));
    assert!(
        backdrop.is_some(),
        "synthetic 8x8 BMP must decode into WallpaperBackdrop"
    );

    let _ = window_handle.update(cx, |_, window, cx| {
        shell_view.update(cx, |shell, cx| {
            shell.set_wallpaper_backdrop_for_test(backdrop);
            shell.set_glass_background(orbit_ui::GlassBackgroundMode::Wallpaper, window, cx);
            assert_eq!(
                shell.applied_glass_background,
                Some(orbit_ui::GlassBackgroundMode::Solid)
            );

            shell.select_theme_preset(ThemePreset::Nord, window, cx);
            assert_eq!(OrbitTheme::get(cx).preset, ThemePreset::Nord);
            assert_eq!(
                OrbitTheme::get(cx).glass_background,
                orbit_ui::GlassBackgroundMode::Wallpaper
            );
            assert_eq!(
                orbit_ui::OrbitTheme::get(cx).surface.bg_app,
                OrbitTheme::get(cx).surface.bg_app
            );
            assert_eq!(orbit_ui::OrbitTheme::get(cx).glass_config, custom_glass);

            OrbitShell::apply_mono_font_theme("Fira Code", cx);
            assert_eq!(
                orbit_ui::OrbitTheme::get(cx).typography.mono_family.as_ref(),
                "Fira Code"
            );
        });
        window.render_frame(cx);
    });

    // Switch back to Solid cleanly.
    let _ = window_handle.update(cx, |_, window, cx| {
        shell_view.update(cx, |shell, cx| {
            shell.set_glass_background(orbit_ui::GlassBackgroundMode::Solid, window, cx);
            assert_eq!(
                shell.applied_glass_background,
                Some(orbit_ui::GlassBackgroundMode::Solid)
            );
        });
        window.render_frame(cx);
    });
}

mod render_perf;
