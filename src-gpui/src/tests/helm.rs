use orbit_core::helm::{HelmReleaseDetail, HelmReleaseSummary, HelmRevisionInfo, HelmStorageDriver};

use crate::components::{
    HelmDetailLoadStatus, HelmValuesMode, ResourceDrawerState, ResourceDrawerTabId,
    ResourceDrawerTarget,
};
use crate::state::{ClusterBridgeCommand, HelmReleasesLoadStatus, HelmReleasesState};

fn sample_summary(name: &str, namespace: &str) -> HelmReleaseSummary {
    HelmReleaseSummary {
        name: name.to_string(),
        namespace: namespace.to_string(),
        chart_name: "ingress-nginx".to_string(),
        chart_version: "4.11.0".to_string(),
        app_version: "1.11.2".to_string(),
        revision: 5,
        total_revisions: 5,
        status: "deployed".to_string(),
        updated_at: Some("2026-12-28T11:52:08Z".to_string()),
        updated_age: "2h".to_string(),
        description: "Upgrade complete".to_string(),
        driver: HelmStorageDriver::Secret,
    }
}

fn sample_detail(name: &str, namespace: &str, revision: i64) -> HelmReleaseDetail {
    HelmReleaseDetail {
        name: name.to_string(),
        namespace: namespace.to_string(),
        revision,
        latest_revision: 5,
        status: if revision == 5 {
            "deployed".to_string()
        } else {
            "superseded".to_string()
        },
        chart_name: "ingress-nginx".to_string(),
        chart_version: "4.11.0".to_string(),
        app_version: "1.11.2".to_string(),
        first_deployed: Some("2026-08-12T09:14:22Z".to_string()),
        last_deployed: Some("2026-12-28T11:52:08Z".to_string()),
        updated_age: "2h".to_string(),
        description: "Upgrade complete".to_string(),
        notes: "Controller installed.".to_string(),
        driver: HelmStorageDriver::Secret,
        user_values_yaml: "controller:\n  replicaCount: 3\n".to_string(),
        computed_values_yaml: "controller:\n  replicaCount: 3\n  metrics:\n    enabled: false\n"
            .to_string(),
        manifest: "---\napiVersion: v1\nkind: ServiceAccount\n".to_string(),
        revisions: vec![
            HelmRevisionInfo {
                revision: 5,
                status: "deployed".to_string(),
                chart_name: "ingress-nginx".to_string(),
                chart_version: "4.11.0".to_string(),
                app_version: "1.11.2".to_string(),
                updated_at: None,
                updated_age: "2h".to_string(),
                description: "Upgrade complete".to_string(),
                driver: HelmStorageDriver::Secret,
                is_latest: true,
            },
            HelmRevisionInfo {
                revision: 4,
                status: "superseded".to_string(),
                chart_name: "ingress-nginx".to_string(),
                chart_version: "4.10.1".to_string(),
                app_version: "1.10.1".to_string(),
                updated_at: None,
                updated_age: "5d".to_string(),
                description: "Upgrade complete".to_string(),
                driver: HelmStorageDriver::Secret,
                is_latest: false,
            },
        ],
    }
}

#[test]
fn helm_state_generation_guards_ignore_stale_load_and_failure_responses() {
    let mut state = HelmReleasesState::new();
    let ClusterBridgeCommand::LoadHelmReleases { generation: g1, .. } =
        state.begin_load_for_cluster("prod", None)
    else {
        panic!("expected LoadHelmReleases");
    };
    let ClusterBridgeCommand::LoadHelmReleases { generation: g2, .. } =
        state.begin_load_for_cluster("prod", None)
    else {
        panic!("expected LoadHelmReleases");
    };

    assert!(!state.apply_loaded("prod", g1, vec![sample_summary("old", "default")]));
    assert!(!state.apply_failed("prod", g1, false, "stale error".to_string()));
    assert!(!state.apply_loaded("other-cluster", g2, vec![sample_summary("x", "default")]));
    assert!(state.apply_loaded("prod", g2, vec![sample_summary("ingress-nginx", "ingress")]));
    assert_eq!(state.status, HelmReleasesLoadStatus::Loaded);
    assert_eq!(state.releases.len(), 1);
    assert_eq!(state.badge_count(), Some(1));
}

#[test]
fn helm_state_marks_forbidden_distinct_from_generic_error() {
    let mut state = HelmReleasesState::new();
    let ClusterBridgeCommand::LoadHelmReleases { generation, .. } =
        state.begin_load_for_cluster("prod", None)
    else {
        panic!("expected LoadHelmReleases");
    };

    assert!(state.apply_failed("prod", generation, true, "403 Forbidden".to_string()));
    assert_eq!(state.status, HelmReleasesLoadStatus::Forbidden);
    assert_eq!(state.badge_count(), None);
}

#[test]
fn helm_state_resets_cleanly_on_disconnect_and_cluster_switch() {
    let mut state = HelmReleasesState::new();
    let ClusterBridgeCommand::LoadHelmReleases { generation, .. } =
        state.begin_load_for_cluster("prod", None)
    else {
        panic!("expected LoadHelmReleases");
    };
    state.apply_loaded("prod", generation, vec![sample_summary("app", "default")]);

    state.reset_for_disconnected();
    assert_eq!(state.status, HelmReleasesLoadStatus::Idle);
    assert!(state.releases.is_empty());
    assert!(state.cluster_id.is_none());
}

#[test]
fn helm_state_needs_reload_when_namespace_scope_changes_after_forbidden() {
    let mut state = HelmReleasesState::new();
    let ClusterBridgeCommand::LoadHelmReleases { generation, .. } =
        state.begin_load_for_cluster("prod", None)
    else {
        panic!("expected LoadHelmReleases");
    };
    state.apply_failed("prod", generation, true, "403".to_string());
    assert!(state.needs_reload_for_namespaces(Some(&["ingress".to_string()])));

    let ClusterBridgeCommand::LoadHelmReleases { generation: g2, .. } =
        state.begin_load_for_cluster("prod", Some(vec!["ingress".to_string()]))
    else {
        panic!("expected LoadHelmReleases");
    };
    state.apply_loaded("prod", g2, vec![sample_summary("ingress-nginx", "ingress")]);
    assert!(!state.needs_reload_for_namespaces(Some(&["ingress".to_string()])));
    assert!(state.needs_reload_for_namespaces(Some(&["prod".to_string()])));
    assert!(state.needs_reload_for_namespaces(None));
}

#[test]
fn helm_drawer_open_dispatches_detail_load_and_ignores_stale_generation() {
    let mut drawer = ResourceDrawerState::default();
    let cmd = drawer.open_or_switch(
        Some("prod"),
        ResourceDrawerTarget::HelmRelease {
            name: "ingress-nginx".to_string(),
            namespace: "ingress".to_string(),
        },
        ResourceDrawerTabId::Overview,
    );
    let Some(ClusterBridgeCommand::LoadHelmReleaseDetail {
        generation: g1,
        revision: None,
        ..
    }) = cmd
    else {
        panic!("expected LoadHelmReleaseDetail for latest revision");
    };

    assert!(!drawer.apply_helm_detail_loaded("prod", g1 + 99, sample_detail("ingress-nginx", "ingress", 5)));
    assert!(drawer.apply_helm_detail_loaded("prod", g1, sample_detail("ingress-nginx", "ingress", 5)));
    assert_eq!(drawer.helm_detail_status, HelmDetailLoadStatus::Loaded);
    assert_eq!(drawer.helm_detail.as_ref().map(|d| d.revision), Some(5));
}

#[test]
fn helm_drawer_select_historical_revision_and_return_to_latest() {
    let mut drawer = ResourceDrawerState::default();
    let _ = drawer.open_or_switch(
        Some("prod"),
        ResourceDrawerTarget::HelmRelease {
            name: "ingress-nginx".to_string(),
            namespace: "ingress".to_string(),
        },
        ResourceDrawerTabId::Overview,
    );

    let Some(ClusterBridgeCommand::LoadHelmReleaseDetail {
        generation: g_hist,
        revision: Some(4),
        ..
    }) = drawer.select_helm_revision(Some("prod"), Some(4))
    else {
        panic!("expected revision 4 load");
    };
    assert!(drawer.apply_helm_detail_loaded(
        "prod",
        g_hist,
        sample_detail("ingress-nginx", "ingress", 4)
    ));
    assert_eq!(drawer.helm_detail.as_ref().map(|d| d.revision), Some(4));

    let Some(ClusterBridgeCommand::LoadHelmReleaseDetail {
        revision: None, ..
    }) = drawer.select_helm_revision(Some("prod"), None)
    else {
        panic!("expected return-to-latest load");
    };
}

#[test]
fn helm_drawer_values_mode_toggle_and_close_invalidates_inflight() {
    let mut drawer = ResourceDrawerState::default();
    let Some(ClusterBridgeCommand::LoadHelmReleaseDetail { generation: g1, .. }) =
        drawer.open_or_switch(
            Some("prod"),
            ResourceDrawerTarget::HelmRelease {
                name: "ingress-nginx".to_string(),
                namespace: "ingress".to_string(),
            },
            ResourceDrawerTabId::Custom("values".into()),
        )
    else {
        panic!("expected LoadHelmReleaseDetail");
    };

    assert_eq!(drawer.helm_values_mode, HelmValuesMode::UserSupplied);
    drawer.set_helm_values_mode(HelmValuesMode::Computed);
    assert_eq!(drawer.helm_values_mode, HelmValuesMode::Computed);

    drawer.close();
    assert!(!drawer.apply_helm_detail_loaded("prod", g1, sample_detail("ingress-nginx", "ingress", 5)));
    assert_eq!(drawer.helm_detail_status, HelmDetailLoadStatus::Idle);
    assert!(drawer.helm_detail.is_none());
    assert_eq!(drawer.helm_values_mode, HelmValuesMode::UserSupplied);
}

#[test]
fn helm_releases_state_reloads_on_namespace_change_after_error_or_idle() {
    let mut state = HelmReleasesState::new();
    // Idle state always needs reload when narrowing namespace.
    assert!(state.needs_reload_for_namespaces(Some(&["prod".to_string()])));

    let ClusterBridgeCommand::LoadHelmReleases { generation, .. } =
        state.begin_load_for_cluster("prod", None)
    else {
        panic!("expected LoadHelmReleases");
    };
    state.apply_failed("prod", generation, false, "timeout".to_string());
    assert_eq!(state.status, HelmReleasesLoadStatus::Error);
    assert!(state.needs_reload_for_namespaces(Some(&["prod".to_string()])));
}

#[test]
fn helm_release_columns_define_expected_seven_columns() {
    let cols = crate::views::helm_releases::helm_release_columns();
    let ids: Vec<&str> = cols.iter().map(|c| c.id.as_ref()).collect();
    assert_eq!(
        ids,
        vec![
            "name",
            "namespace",
            "chart",
            "app_version",
            "revision",
            "status",
            "updated"
        ]
    );
}

#[test]
fn filter_and_sort_helm_releases_sorts_by_revision_and_filters_by_chip_and_namespace() {
    use crate::components::data_table::{SortDirection, SortState};
    use crate::views::helm_releases::filter_and_sort_helm_releases;

    let mut r1 = sample_summary("ingress-nginx", "ingress");
    r1.revision = 5;
    r1.status = "deployed".to_string();
    let mut r2 = sample_summary("payments-api", "prod");
    r2.revision = 3;
    r2.status = "failed".to_string();
    let mut r3 = sample_summary("redis-cache", "cache");
    r3.revision = 1;
    r3.status = "pending-upgrade".to_string();
    let releases = vec![r1, r2, r3];

    let pending = filter_and_sort_helm_releases(&releases, &[], "", Some("pending"), None);
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].name, "redis-cache");

    let by_rev_desc = filter_and_sort_helm_releases(
        &releases,
        &[],
        "",
        Some("all"),
        Some(&SortState {
            column_id: "revision".to_string(),
            direction: SortDirection::Desc,
        }),
    );
    assert_eq!(by_rev_desc[0].revision, 5);
    assert_eq!(by_rev_desc[2].revision, 1);

    let ns_filtered =
        filter_and_sort_helm_releases(&releases, &["prod".to_string()], "", None, None);
    assert_eq!(ns_filtered.len(), 1);
    assert_eq!(ns_filtered[0].name, "payments-api");
}

#[test]
fn helm_releases_presentation_mode_handles_forbidden_error_and_table() {
    use crate::views::helm_releases::{
        HelmReleasesPresentationMode, helm_releases_presentation_mode,
    };

    let mut state = HelmReleasesState::new();
    assert_eq!(
        helm_releases_presentation_mode(&state),
        HelmReleasesPresentationMode::Table
    );
    state.status = HelmReleasesLoadStatus::Forbidden;
    assert_eq!(
        helm_releases_presentation_mode(&state),
        HelmReleasesPresentationMode::ForbiddenCard
    );
    state.status = HelmReleasesLoadStatus::Error;
    assert_eq!(
        helm_releases_presentation_mode(&state),
        HelmReleasesPresentationMode::ErrorCard
    );
}

#[test]
fn helm_release_matches_search_and_row_cache_reuses_and_invalidates_on_namespace() {
    use std::rc::Rc;
    use crate::views::helm_releases::{
        cached_filtered_helm_releases, helm_release_matches_search,
    };

    let rel = sample_summary("ingress-nginx", "ingress");
    assert!(helm_release_matches_search(&rel, "ingress"));
    assert!(helm_release_matches_search(&rel, "deployed"));
    assert!(!helm_release_matches_search(&rel, "nonexistent"));

    let mut state = HelmReleasesState::new();
    let ClusterBridgeCommand::LoadHelmReleases { generation, .. } =
        state.begin_load_for_cluster("prod", None)
    else {
        panic!("expected LoadHelmReleases");
    };
    state.apply_loaded(
        "prod",
        generation,
        vec![rel, sample_summary("payments-api", "prod")],
    );

    let first = cached_filtered_helm_releases(&state, &[]);
    let second = cached_filtered_helm_releases(&state, &[]);
    assert!(Rc::ptr_eq(&first, &second));
    assert_eq!(first.len(), 2);

    let scoped = cached_filtered_helm_releases(&state, &["prod".to_string()]);
    assert!(!Rc::ptr_eq(&first, &scoped));
    assert_eq!(scoped.len(), 1);
    assert_eq!(scoped[0].name, "payments-api");
}
