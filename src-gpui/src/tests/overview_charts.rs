use super::*;
use crate::theme::ui_bridge::sync_ui_theme;
use crate::theme::{AccentColor, OrbitTheme, SemanticColorsPreference, ThemeMode, UiStyle};
use gpui::{TestAppContext, WindowAppearance, rgb};

fn resolve_test_theme(mode: ThemeMode) -> OrbitTheme {
    let appearance = match mode {
        ThemeMode::Light => WindowAppearance::Light,
        _ => WindowAppearance::Dark,
    };
    OrbitTheme::resolve(
        mode,
        UiStyle::Flat,
        AccentColor::Blue,
        SemanticColorsPreference::default(),
        appearance,
    )
}

#[test]
fn test_filter_positive_slices_drops_zero_negative_and_nan() {
    let color = rgb(0x3b82f6);
    let slices = vec![
        ChartSliceDatum::new("Zero", 0.0, "0", color),
        ChartSliceDatum::new("Negative", -2.0, "-2", color),
        ChartSliceDatum::new("NaN", f32::NAN, "NaN", color),
        ChartSliceDatum::new("Inf", f32::INFINITY, "Inf", color),
        ChartSliceDatum::new("Valid", 5.0, "5", color),
    ];

    let filtered = filter_positive_slices(&slices);
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].label.as_ref(), "Valid");
    assert_eq!(filtered[0].value, 5.0);
}

#[test]
fn test_sanitize_bar_data_clamps_invalid_values() {
    let color = rgb(0x22c55e);
    let bars = vec![
        ChartBarDatum::new("Neg", -1.0, "-1", color),
        ChartBarDatum::new("NaN", f64::NAN, "NaN", color),
        ChartBarDatum::new("Inf", f64::INFINITY, "Inf", color),
        ChartBarDatum::new("Valid", 42.0, "42", color),
    ];

    let sanitized = sanitize_bar_data(&bars);
    assert_eq!(sanitized.len(), 4);
    assert_eq!(sanitized[0].value, 0.0);
    assert_eq!(sanitized[1].value, 0.0);
    assert_eq!(sanitized[2].value, 0.0);
    assert_eq!(sanitized[3].value, 42.0);
}

#[test]
fn test_has_plottable_bar_values() {
    let color = rgb(0x22c55e);
    assert!(!has_plottable_bar_values(&[]));
    assert!(!has_plottable_bar_values(&[
        ChartBarDatum::new("A", 0.0, "0", color),
        ChartBarDatum::new("B", 0.0, "0", color),
    ]));
    assert!(has_plottable_bar_values(&[
        ChartBarDatum::new("A", 0.0, "0", color),
        ChartBarDatum::new("B", 3.5, "3.5", color),
    ]));
}

#[gpui::test]
fn test_overview_chart_cards_render_light_and_dark_without_panics(cx: &mut TestAppContext) {
    let light = resolve_test_theme(ThemeMode::Light);
    let dark = resolve_test_theme(ThemeMode::Dark);

    cx.update(|cx| {
        orbit_ui::init(cx);

        for theme in [&light, &dark] {
            sync_ui_theme(theme, cx);

            let slices = vec![
                ChartSliceDatum::new("Ready", 4.0, "4", theme.semantic.success.solid),
                ChartSliceDatum::new("Failed", 0.0, "0", theme.semantic.danger.solid),
            ];
            let _populated_pie = render_donut_chart_card(
                "test-populated-pie",
                "Node Health",
                Some("4 total"),
                &slices,
                None,
                "No node health data",
                theme,
            );
            let _empty_pie = render_donut_chart_card(
                "test-empty-pie",
                "Empty Health",
                None,
                &[],
                Some("Partial fetch warning"),
                "No data available",
                theme,
            );

            let bars = vec![
                ChartBarDatum::new("Nodes", 3.0, "3", theme.k8s.node),
                ChartBarDatum::new("Pods", 24.0, "24", theme.k8s.pod),
            ];
            let _populated_bar = render_bar_chart_card(
                "test-populated-bar",
                "Resource Distribution",
                Some("Across cluster"),
                &bars,
                false,
                "No resources",
                theme,
            );
            let _horizontal_bar = render_bar_chart_card(
                "test-horizontal-bar",
                "StorageClass Capacity",
                None,
                &bars,
                true,
                "No storage classes",
                theme,
            );
            let _empty_bar = render_bar_chart_card(
                "test-empty-bar",
                "Empty Bars",
                None,
                &[],
                false,
                "No data available",
                theme,
            );
        }
    });
}

#[test]
fn test_cluster_health_chart_slices_excludes_non_bar_segments() {
    use crate::views::overview::{cluster_health_chart_slices, health_breakdown_sections};
    use orbit_core::kubernetes::overview::{
        ClusterOverallHealth, ClusterOverviewSummary, DeploymentHealthSummary, NodeHealthSummary,
        PodHealthSummary, ServiceSummary,
    };

    let theme = resolve_test_theme(ThemeMode::Dark);
    let summary = ClusterOverviewSummary {
        overall_health: ClusterOverallHealth::Degraded,
        k8s_version: Some("v1.31.0".to_string()),
        nodes: NodeHealthSummary {
            total: 4,
            ready: 3,
            not_ready: 1,
            cordoned: 1,
            unknown: 0,
            error: None,
        },
        pods: PodHealthSummary {
            total: 10,
            running: 7,
            pending: 1,
            failed: 1,
            crash_loop: 1,
            succeeded: 1,
            error: None,
            ..Default::default()
        },
        deployments: DeploymentHealthSummary::default(),
        services: ServiceSummary::default(),
    };

    let [node_section, pod_section] = health_breakdown_sections(&summary, &theme);

    let node_slices = cluster_health_chart_slices(&node_section);
    assert_eq!(node_slices.len(), 3);
    assert!(node_slices.iter().all(|s| s.label.as_ref() != "Cordoned"));
    assert_eq!(node_slices[0].label.as_ref(), "Ready");
    assert_eq!(node_slices[0].value, 3.0);
    assert_eq!(node_slices[1].label.as_ref(), "NotReady");
    assert_eq!(node_slices[1].value, 1.0);

    let pod_slices = cluster_health_chart_slices(&pod_section);
    assert_eq!(pod_slices.len(), 4);
    assert!(pod_slices.iter().all(|s| s.label.as_ref() != "CrashLoop"));
    assert_eq!(pod_slices[0].label.as_ref(), "Running");
    assert_eq!(pod_slices[0].value, 7.0);
}

#[test]
fn test_cluster_resource_bar_data_maps_four_resource_kinds() {
    use crate::theme::K8sResourceKind;
    use crate::views::overview::cluster_resource_bar_data;
    use orbit_core::kubernetes::overview::{
        ClusterOverallHealth, ClusterOverviewSummary, DeploymentHealthSummary, NodeHealthSummary,
        PodHealthSummary, ServiceSummary,
    };

    let theme = resolve_test_theme(ThemeMode::Dark);
    let summary = ClusterOverviewSummary {
        overall_health: ClusterOverallHealth::Healthy,
        k8s_version: None,
        nodes: NodeHealthSummary {
            total: 3,
            ..Default::default()
        },
        pods: PodHealthSummary {
            total: 42,
            ..Default::default()
        },
        deployments: DeploymentHealthSummary {
            total: 12,
            ..Default::default()
        },
        services: ServiceSummary {
            total: 8,
            ..Default::default()
        },
    };

    let bars = cluster_resource_bar_data(&summary, &theme);
    assert_eq!(bars.len(), 4);
    assert_eq!(bars[0].label.as_ref(), "Nodes");
    assert_eq!(bars[0].value, 3.0);
    assert_eq!(bars[0].color, theme.k8s_color(K8sResourceKind::Node));
    assert_eq!(bars[1].label.as_ref(), "Pods");
    assert_eq!(bars[1].value, 42.0);
    assert_eq!(bars[1].color, theme.k8s_color(K8sResourceKind::Pod));
    assert_eq!(bars[2].label.as_ref(), "Deployments");
    assert_eq!(bars[2].value, 12.0);
    assert_eq!(bars[2].color, theme.k8s_color(K8sResourceKind::Deployment));
    assert_eq!(bars[3].label.as_ref(), "Services");
    assert_eq!(bars[3].value, 8.0);
    assert_eq!(bars[3].color, theme.k8s_color(K8sResourceKind::Service));
}

#[test]
fn test_workloads_health_chart_slices_maps_healthy_degraded_failed() {
    use crate::views::workloads_overview::workloads_health_chart_slices;
    use orbit_core::kubernetes::workloads_overview::WorkloadHealthCounts;

    let theme = resolve_test_theme(ThemeMode::Dark);
    let counts = WorkloadHealthCounts {
        total: 10,
        healthy: 7,
        degraded: 2,
        failed: 1,
    };

    let slices = workloads_health_chart_slices(counts, &theme);
    assert_eq!(slices.len(), 3);
    assert_eq!(slices[0].label.as_ref(), "Healthy");
    assert_eq!(slices[0].value, 7.0);
    assert_eq!(slices[0].color, theme.semantic.success.solid);
    assert_eq!(slices[1].label.as_ref(), "Degraded");
    assert_eq!(slices[1].value, 2.0);
    assert_eq!(slices[1].color, theme.semantic.warning.solid);
    assert_eq!(slices[2].label.as_ref(), "Failed");
    assert_eq!(slices[2].value, 1.0);
    assert_eq!(slices[2].color, theme.semantic.danger.solid);
}

#[test]
fn test_workloads_controller_bar_data_maps_eight_controllers() {
    use crate::state::NamespaceFilterState;
    use crate::views::workloads_overview::{workload_summary_cards, workloads_controller_bar_data};
    use orbit_core::kubernetes::workloads_overview::{
        WorkloadHealthItem, WorkloadHealthStatus, WorkloadKindSnapshot, WorkloadsOverviewSnapshot,
    };

    let theme = resolve_test_theme(ThemeMode::Dark);
    let namespaces = NamespaceFilterState::default();
    let snapshot = WorkloadsOverviewSnapshot {
        pods: WorkloadKindSnapshot {
            items: vec![
                WorkloadHealthItem {
                    namespace: "default".to_string(),
                    status: WorkloadHealthStatus::Healthy,
                },
                WorkloadHealthItem {
                    namespace: "default".to_string(),
                    status: WorkloadHealthStatus::Failed,
                },
            ],
            error: None,
        },
        deployments: WorkloadKindSnapshot {
            items: vec![WorkloadHealthItem {
                namespace: "default".to_string(),
                status: WorkloadHealthStatus::Healthy,
            }],
            error: None,
        },
        ..Default::default()
    };

    let cards = workload_summary_cards(&snapshot, &namespaces, &theme);
    let bars = workloads_controller_bar_data(&cards);

    assert_eq!(bars.len(), 8);
    assert_eq!(bars[0].label.as_ref(), cards[0].title);
    assert_eq!(bars[0].value, cards[0].counts.total as f64);
    assert_eq!(bars[0].color, cards[0].kind_color);
    assert_eq!(bars[1].label.as_ref(), cards[1].title);
    assert_eq!(bars[1].value, cards[1].counts.total as f64);
}

#[test]
fn test_storage_capacity_chart_slices_maps_gib_and_colors() {
    use crate::views::storage_overview::storage_capacity_chart_slices;
    use orbit_core::kubernetes::storage_overview::{StorageCapacitySummary, format_storage_gib};

    let theme = resolve_test_theme(ThemeMode::Dark);
    let cap = StorageCapacitySummary {
        total_gib: 160.0,
        bound_gib: 100.0,
        available_gib: 40.0,
        released_gib: 15.0,
        failed_gib: 5.0,
        bound_pct: 62,
        available_pct: 25,
    };

    let slices = storage_capacity_chart_slices(&cap, &theme);
    assert_eq!(slices.len(), 4);
    assert_eq!(slices[0].label.as_ref(), "Bound");
    assert_eq!(slices[0].value, 100.0);
    assert_eq!(slices[0].display_value.as_ref(), format_storage_gib(100.0));
    assert_eq!(slices[0].color, theme.semantic.success.solid);
    assert_eq!(slices[1].label.as_ref(), "Available");
    assert_eq!(slices[1].value, 40.0);
    assert_eq!(slices[1].color, theme.semantic.info.solid);
    assert_eq!(slices[2].label.as_ref(), "Released");
    assert_eq!(slices[2].value, 15.0);
    assert_eq!(slices[2].color, theme.semantic.warning.solid);
    assert_eq!(slices[3].label.as_ref(), "Failed");
    assert_eq!(slices[3].value, 5.0);
    assert_eq!(slices[3].color, theme.semantic.danger.solid);
}

#[test]
fn test_storage_class_bar_data_maps_capacity_entries() {
    use crate::views::storage_overview::storage_class_bar_data;
    use orbit_core::kubernetes::storage_overview::{StorageClassCapacityEntry, format_storage_gib};

    let theme = resolve_test_theme(ThemeMode::Dark);
    assert!(storage_class_bar_data(&[], &theme).is_empty());

    let entries = vec![
        StorageClassCapacityEntry {
            name: "gp3".to_string(),
            volume_count: 4,
            total_gib: 120.0,
            share_pct: 75,
            provisioner: Some("ebs.csi.aws.com".to_string()),
            allow_volume_expansion: Some(true),
        },
        StorageClassCapacityEntry {
            name: "standard".to_string(),
            volume_count: 1,
            total_gib: 40.0,
            share_pct: 25,
            provisioner: None,
            allow_volume_expansion: None,
        },
    ];

    let bars = storage_class_bar_data(&entries, &theme);
    assert_eq!(bars.len(), 2);
    assert_eq!(bars[0].label.as_ref(), "gp3");
    assert_eq!(bars[0].value, 120.0);
    assert_eq!(bars[0].display_value.as_ref(), format_storage_gib(120.0));
    assert_eq!(bars[1].label.as_ref(), "standard");
    assert_eq!(bars[1].value, 40.0);
}

fn sample_policy(name: &str, kind: &str, status: &str, violations: i32) -> orbit_core::kubernetes::models::PolicyInfo {
    orbit_core::kubernetes::models::PolicyInfo {
        uid: format!("uid-{name}"),
        name: name.to_string(),
        r#type: kind.to_string(),
        scope: "Namespaced".to_string(),
        namespace: "default".to_string(),
        status: status.to_string(),
        mode: "enforce".to_string(),
        violations,
        last_updated: "1h".to_string(),
        description: "policy".to_string(),
        rules: String::new(),
        kind: kind.to_string(),
    }
}

#[test]
fn test_security_status_chart_slices_groups_statuses_and_violations() {
    use crate::views::security_overview::security_status_chart_slices;

    let theme = resolve_test_theme(ThemeMode::Dark);
    let policies = vec![
        sample_policy("p1", "NetworkPolicy", "Active", 0),
        sample_policy("p2", "ClusterPolicy", "Audit", 0),
        sample_policy("p3", "ClusterPolicy", "Active", 3),
        sample_policy("p4", "Constraint", "Unknown", 0),
    ];

    let slices = security_status_chart_slices(&policies, &theme);
    assert_eq!(slices.len(), 4);
    assert_eq!(slices[0].label.as_ref(), "Active / Compliant");
    assert_eq!(slices[0].value, 1.0);
    assert_eq!(slices[0].color, theme.semantic.success.solid);
    assert_eq!(slices[1].label.as_ref(), "Warning / Audit");
    assert_eq!(slices[1].value, 1.0);
    assert_eq!(slices[1].color, theme.semantic.warning.solid);
    assert_eq!(slices[2].label.as_ref(), "Violated / Failed");
    assert_eq!(slices[2].value, 1.0);
    assert_eq!(slices[2].color, theme.semantic.danger.solid);
    assert_eq!(slices[3].label.as_ref(), "Other");
    assert_eq!(slices[3].value, 1.0);
}

#[test]
fn test_security_type_bar_data_aggregates_policy_types_deterministically() {
    use crate::views::security_overview::security_type_bar_data;

    let theme = resolve_test_theme(ThemeMode::Dark);
    let policies = vec![
        sample_policy("a", "NetworkPolicy", "Active", 0),
        sample_policy("b", "ClusterPolicy", "Active", 2),
        sample_policy("c", "ClusterPolicy", "Active", 1),
        sample_policy("d", "AuthorizationPolicy", "Active", 0),
    ];

    let bars = security_type_bar_data(&policies, &theme);
    assert_eq!(bars.len(), 3);
    assert_eq!(bars[0].label.as_ref(), "ClusterPolicy");
    assert_eq!(bars[0].value, 2.0);
    assert_eq!(bars[0].display_value.as_ref(), "2 (3 violations)");
    // Tie-break alphabetically: AuthorizationPolicy before NetworkPolicy
    assert_eq!(bars[1].label.as_ref(), "AuthorizationPolicy");
    assert_eq!(bars[1].value, 1.0);
    assert_eq!(bars[1].display_value.as_ref(), "1");
    assert_eq!(bars[2].label.as_ref(), "NetworkPolicy");
    assert_eq!(bars[2].value, 1.0);
}
