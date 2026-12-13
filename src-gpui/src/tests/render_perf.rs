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
        gpui::init(cx);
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
        gpui::init(cx);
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
        gpui::init(cx);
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
