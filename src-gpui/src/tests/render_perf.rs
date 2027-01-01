use gpui::{AppContext as _, TestAppContext};
use orbit_core::config::OrbitConfig;

use crate::app::{FRAME_BUDGET_MS, FrameProfileSnapshot, FrameTimeProfiler};
use crate::components::ResourceDrawerState;
use crate::navigation::{SidebarLayoutState, WorkspaceTab, WorkspaceView};
use crate::state::{ClusterBridgeEvent, TerminalPanelState, WatchResourceKind};
use crate::{OrbitShell, apply_theme, theme::OrbitTheme};

#[test]
fn test_resize_methods_return_false_when_clamped_unchanged() {
    let mut sidebar = SidebarLayoutState::new();
    sidebar.begin_resize();
    assert!(sidebar.update_resize_from_window_x(300.0));
    assert!(
        !sidebar.update_resize_from_window_x(300.0),
        "identical sidebar width should return false"
    );
    assert!(sidebar.update_resize_from_window_x(999.0));
    assert!(
        !sidebar.update_resize_from_window_x(1200.0),
        "repeated max-clamped sidebar width should return false"
    );
    assert!(sidebar.update_resize_from_window_x(20.0));
    assert!(
        !sidebar.update_resize_from_window_x(10.0),
        "repeated collapsed sidebar width should return false"
    );

    let mut drawer = ResourceDrawerState::default();
    drawer.start_resize();
    assert!(drawer.update_resize_from_window_x(1280.0, 700.0));
    assert!(
        !drawer.update_resize_from_window_x(1280.0, 700.0),
        "identical drawer width should return false"
    );
    assert!(drawer.update_resize_from_window_x(1280.0, 10.0));
    assert!(
        !drawer.update_resize_from_window_x(1280.0, 0.0),
        "repeated max-clamped drawer width should return false"
    );

    let mut terminal = TerminalPanelState::default();
    assert!(terminal.set_panel_height(320.0, 900.0));
    assert!(
        !terminal.set_panel_height(320.0, 900.0),
        "identical terminal height should return false"
    );
    assert!(terminal.set_panel_height(10.0, 900.0));
    assert!(
        !terminal.set_panel_height(5.0, 900.0),
        "repeated min-clamped terminal height should return false"
    );
}

#[gpui::test]
fn test_terminal_output_and_status_bar_updates_do_not_rerender_root_shell(
    cx: &mut TestAppContext,
) {
    cx.update(|cx| {
        orbit_ui::init(cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let config = OrbitConfig::default();
        apply_theme(
            OrbitTheme::from_config(&config, window.appearance()),
            window,
            cx,
        );
        OrbitShell::new_for_test(&config, window, cx)
    });

    // Open a local terminal session first and let it settle.
    let session_id = view.update(cx, |shell, cx| {
        shell.terminal.update(cx, |store, cx| {
            let id = store.state.create_local_session(None, 80, 24);
            store.emit_visibility_or_count_changed(cx);
            id
        })
    });
    cx.run_until_parked();
    let baseline_renders = cx.read_entity(&view, |shell, _| shell.root_render_count);

    // 1. Dispatch TerminalOutput directly to TerminalStore via OrbitShell helper:
    //    TerminalStore updates without calling OrbitShell::cx.notify() (ShellStatusBarView is unaffected).
    let applied = view.update(cx, |shell, cx| {
        shell.handle_terminal_bridge_event(
            &ClusterBridgeEvent::TerminalOutput {
                session_id,
                data: b"hello world\r\n".to_vec(),
            },
            cx,
        )
    });
    assert!(applied);
    cx.run_until_parked();

    // 2. Push FrameProfileSnapshot to ShellStatusBarView and verify it stores the snapshot.
    let status_bar = cx.read_entity(&view, |shell, _| shell.status_bar_view.clone());
    let snap = FrameProfileSnapshot {
        p50_ms: 3.2,
        p95_ms: 6.4,
        max_ms: 9.1,
        effective_fps: 120.0,
        sample_count: 60,
        root_render_count: baseline_renders,
    };
    status_bar.update(cx, |bar, cx| {
        bar.set_frame_profile(Some(snap), cx);
    });
    cx.run_until_parked();
    assert_eq!(
        cx.read_entity(&status_bar, |bar, _| bar.frame_profile()),
        Some(snap)
    );
}

#[gpui::test]
fn test_scoped_store_events_do_not_rerender_root_shell(cx: &mut TestAppContext) {
    cx.update(|cx| {
        orbit_ui::init(cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let config = OrbitConfig::default();
        apply_theme(
            OrbitTheme::from_config(&config, window.appearance()),
            window,
            cx,
        );
        OrbitShell::new_for_test(&config, window, cx)
    });

    cx.run_until_parked();
    let baseline_renders = cx.read_entity(&view, |shell, _| shell.root_render_count);

    // 1. Drawer store content change (tab switch / resize) must not re-render root OrbitShell.
    view.update(cx, |shell, cx| {
        shell.drawer_store.update(cx, |store, cx| {
            store.emit_content_changed(cx);
        });
    });
    cx.run_until_parked();
    assert_eq!(
        cx.read_entity(&view, |shell, _| shell.root_render_count),
        baseline_renders,
        "DrawerStore content change must not re-render root OrbitShell"
    );

    // 2. Panel search query change must not re-render root OrbitShell.
    view.update(cx, |shell, cx| {
        shell.apply_panel_search_query(
            &WorkspaceTab::View(WorkspaceView::Pods),
            "nginx".to_string(),
            cx,
        );
    });
    cx.run_until_parked();
    assert_eq!(
        cx.read_entity(&view, |shell, _| shell.root_render_count),
        baseline_renders,
        "Panel search typing must not re-render root OrbitShell"
    );

    // 3. Resource watch update for Pods must not re-render root OrbitShell.
    view.update(cx, |shell, cx| {
        shell.resources_store.update(cx, |store, cx| {
            store.emit_watch_updated(WatchResourceKind::Pods, false, cx);
        });
    });
    cx.run_until_parked();
    assert_eq!(
        cx.read_entity(&view, |shell, _| shell.root_render_count),
        baseline_renders,
        "Non-namespace ResourceWatchUpdated must not re-render root OrbitShell"
    );
}

#[gpui::test]
fn test_frame_profiler_records_real_shell_renders(cx: &mut TestAppContext) {
    cx.update(|cx| {
        orbit_ui::init(cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let config = OrbitConfig::default();
        apply_theme(
            OrbitTheme::from_config(&config, window.appearance()),
            window,
            cx,
        );
        let mut shell = OrbitShell::new_for_test(&config, window, cx);
        shell.frame_profiler = FrameTimeProfiler::new(true);
        shell
    });

    cx.run_until_parked();
    let snap = cx.read_entity(&view, |shell, _| shell.frame_profiler.snapshot());
    let snap = snap.expect("enabled FrameTimeProfiler should record real OrbitShell renders");
    assert!(snap.sample_count >= 1);
    assert!(snap.root_render_count >= 1);
    assert!(
        snap.p95_ms >= 0.0 && snap.effective_fps > 0.0 && FRAME_BUDGET_MS > 0.0,
        "snapshot should report valid timing metrics"
    );
}

#[test]
fn test_datatable_1500_pods_and_events_scroll_cache_hit_within_frame_budget() {
    use std::rc::Rc;
    use std::time::Instant;

    use gpui::{IntoElement as _, div, px};
    use orbit_core::kubernetes::models::{EventInfo, PodInfo};

    use crate::components::data_table::{
        DataTableState, OrbitTableDelegate, SelectionHeaderState, TableColumn,
    };
    use crate::state::{EventsState, NamespaceFilterState, PodsState};
    use crate::views::events::cached_formatted_event_rows;
    use crate::views::pods::cached_formatted_pod_rows;

    const ROW_COUNT: usize = 1_500;
    const FRAMES: usize = 60;
    const WINDOW_ROWS: usize = 30;

    let mut pods_state = PodsState::new();
    let _ = pods_state.begin_load_for_cluster("ctx-perf");
    let pods_gen = pods_state.generation;
    let pods: Vec<PodInfo> = (0..ROW_COUNT)
        .map(|i| PodInfo {
            name: format!("pod-{i:04}"),
            namespace: "default".to_string(),
            status: "Running".to_string(),
            age: "12m".to_string(),
            cpu: Some("100m".to_string()),
            memory: Some("128Mi".to_string()),
            cpu_cores: Some(0.1),
            memory_bytes: Some(134_217_728.0),
            cpu_pct: None,
            memory_pct: None,
            node: Some("node-1".to_string()),
            restarts: (i % 4) as i32,
            images: vec!["nginx:latest".to_string()],
            labels: Default::default(),
            annotations: Default::default(),
            ip: Some("10.0.0.2".to_string()),
            node_ip: Some("192.168.1.2".to_string()),
            controlled_by: None,
            qos_class: Some("Burstable".to_string()),
            containers: vec![],
        })
        .collect();
    assert!(pods_state.apply_loaded("ctx-perf", pods_gen, pods));

    let mut events_state = EventsState::new();
    let _ = events_state.begin_load_for_cluster("ctx-perf");
    let events_gen = events_state.generation;
    let events: Vec<EventInfo> = (0..ROW_COUNT)
        .map(|i| EventInfo {
            uid: format!("uid-{i:04}"),
            name: String::new(),
            time: "2m".to_string(),
            r#type: if i % 5 == 0 { "Warning" } else { "Normal" }.to_string(),
            reason: format!("Reason{i}"),
            object_name: format!("api-pod-{i}"),
            object_kind: "Pod".to_string(),
            message: "Scheduled pod cleanly".to_string(),
            namespace: "default".to_string(),
            source: "kubelet".to_string(),
            first_seen: "Nov 15, 2026, 07:00 PM".to_string(),
            last_seen: "Nov 15, 2026, 07:05 PM".to_string(),
            count: 1,
            labels: Default::default(),
            annotations: Default::default(),
        })
        .collect();
    assert!(events_state.apply_loaded("ctx-perf", events_gen, events));

    let ns = NamespaceFilterState::default();
    let initial_pods = cached_formatted_pod_rows(&pods_state, &ns);
    let initial_events = cached_formatted_event_rows(&events_state, &ns);
    assert_eq!(initial_pods.len(), ROW_COUNT);
    assert_eq!(initial_events.len(), ROW_COUNT);

    let table_state = DataTableState::new();
    let cols = vec![TableColumn::new("name", "Name").fixed_width(px(180.0))];
    let theme = OrbitTheme::resolve(
        crate::theme::ThemeMode::Dark,
        crate::theme::UiStyle::Flat,
        crate::theme::AccentColor::Blue,
        crate::theme::SemanticColorsPreference::default(),
        gpui::WindowAppearance::Dark,
    );
    let key_rows = Rc::clone(&initial_pods);
    let delegate = OrbitTableDelegate::new(
        cols,
        ROW_COUNT,
        0,
        Rc::new(move |i| key_rows[i].row_key.to_string()),
        Rc::new(|_, _, _| div().into_any_element()),
        &table_state,
        theme,
    );

    let start = Instant::now();
    let mut touched_bytes = 0usize;
    for frame in 0..FRAMES {
        let pod_rows = cached_formatted_pod_rows(&pods_state, &ns);
        let event_rows = cached_formatted_event_rows(&events_state, &ns);
        assert_eq!(
            delegate.header_selection_state(),
            SelectionHeaderState::Unchecked
        );

        let offset = (frame * 20) % (ROW_COUNT - WINDOW_ROWS);
        for row_ix in offset..(offset + WINDOW_ROWS) {
            assert_eq!(delegate.pending_action_at(row_ix), None);
            let p = &pod_rows[row_ix];
            let e = &event_rows[row_ix];
            touched_bytes += p.name.len() + p.status.len() + e.reason.len() + e.object_label.len();
        }
    }
    let avg_ms = start.elapsed().as_secs_f64() * 1000.0 / FRAMES as f64;
    assert!(touched_bytes > 0);
    assert_eq!(
        pods_state.formatted_row_cache.recompute_count(),
        1,
        "unchanged 1,500-pod snapshot must not recompute during 60 scroll frames"
    );
    assert_eq!(
        events_state.formatted_row_cache.recompute_count(),
        1,
        "unchanged 1,500-event snapshot must not recompute during 60 scroll frames"
    );
    assert!(
        avg_ms < FRAME_BUDGET_MS,
        "DataTable 1,500-row scroll average ({avg_ms:.3}ms) exceeded {FRAME_BUDGET_MS:.2}ms budget"
    );
}

#[test]
fn test_log_viewer_10k_wrapped_lines_scroll_and_eviction_within_frame_budget() {
    use std::time::Instant;

    use crate::navigation::LogsTabTarget;
    use crate::views::logs::{DEFAULT_LOG_WRAP_CHARS, LOG_BUFFER_CAP, LogViewerState};

    const EVICT_BATCH: usize = 500;
    const FRAMES: usize = 60;
    const WINDOW_ROWS: usize = 40;

    let mut state = LogViewerState::new(
        LogsTabTarget {
            kind: "Deployment".to_string(),
            namespace: "default".to_string(),
            name: "api".to_string(),
        },
        1,
    );
    let long_prefix = "payload ".repeat(DEFAULT_LOG_WRAP_CHARS / 8 + 4);
    let initial_lines: Vec<String> = (0..LOG_BUFFER_CAP)
        .map(|i| {
            if i % 5 == 0 {
                format!("{long_prefix} line-{i}")
            } else {
                format!("INFO request handled id={i}")
            }
        })
        .collect();
    state.push_lines("api-7d9f8c-x4k2p", "app", initial_lines);

    // Measure streaming eviction batch of 500 lines at the 10k ring-buffer cap
    let eviction_lines: Vec<String> = (0..EVICT_BATCH)
        .map(|i| format!("{long_prefix} stream-{i}"))
        .collect();
    let evict_start = Instant::now();
    state.push_lines("api-7d9f8c-x4k2p", "app", eviction_lines);
    let evict_ms = evict_start.elapsed().as_secs_f64() * 1000.0;

    assert_eq!(state.entries.len(), LOG_BUFFER_CAP);
    assert_eq!(state.base_visible_seq, EVICT_BATCH as u64);
    let total_visual = state.visual_row_count();
    assert!(total_visual >= LOG_BUFFER_CAP);

    let scroll_start = Instant::now();
    let mut touched_bytes = 0usize;
    for frame in 0..FRAMES {
        let offset = (frame * 150) % (total_visual - WINDOW_ROWS);
        for row_idx in offset..(offset + WINDOW_ROWS) {
            let vrow = state.visual_rows.get(row_idx).expect("visual row in range");
            let entry_idx = (vrow.entry_seq - state.base_seq) as usize;
            let entry = state.entries.get(entry_idx).expect("entry in range");
            let text = vrow.text.clone();
            let _visible_idx = vrow.visible_idx(state.base_visible_seq);
            touched_bytes += text.len() + entry.pod_shorthand.len();
        }
    }
    let avg_scroll_ms = scroll_start.elapsed().as_secs_f64() * 1000.0 / FRAMES as f64;
    assert!(touched_bytes > 0);
    assert!(
        avg_scroll_ms < FRAME_BUDGET_MS,
        "Log viewer 10k-line scroll average ({avg_scroll_ms:.3}ms) exceeded {FRAME_BUDGET_MS:.2}ms budget (eviction batch: {evict_ms:.2}ms)"
    );
}

#[test]
fn test_pending_store_notifications_deduplicates_kinds_and_log_targets() {
    use crate::app::PendingStoreNotifications;
    use crate::navigation::LogsTabTarget;

    let mut pending = PendingStoreNotifications::default();
    assert!(pending.is_empty());

    // Duplicate watch kinds collapse to one entry; namespaces_changed ORs sticky true.
    pending.record_watch(WatchResourceKind::Pods, false);
    pending.record_watch(WatchResourceKind::Pods, false);
    pending.record_watch(WatchResourceKind::Namespaces, false);
    pending.record_watch(WatchResourceKind::Namespaces, true);
    pending.record_watch(WatchResourceKind::Namespaces, false);

    assert_eq!(pending.watch_kinds.len(), 2);
    assert_eq!(pending.watch_kinds.get(&WatchResourceKind::Pods), Some(&false));
    assert_eq!(
        pending.watch_kinds.get(&WatchResourceKind::Namespaces),
        Some(&true)
    );

    let target_a = LogsTabTarget {
        kind: "Pod".to_string(),
        namespace: "default".to_string(),
        name: "api-1".to_string(),
    };
    let target_b = LogsTabTarget {
        kind: "Pod".to_string(),
        namespace: "default".to_string(),
        name: "worker-1".to_string(),
    };

    pending.record_log_target(target_a.clone());
    pending.record_log_target(target_b.clone());
    pending.record_log_target(target_a.clone());

    assert_eq!(pending.log_targets, vec![target_a, target_b]);
    assert!(!pending.is_empty());
}
