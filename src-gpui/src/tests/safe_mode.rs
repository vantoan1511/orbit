use std::time::{Duration, Instant};

use orbit_core::kubernetes::crds::{CrdScope, DynamicResourceSpec};

use crate::state::{
    BulkActionTarget, BulkWorkloadActionKind, ClusterBridgeCommand, SafeModeState,
    SafeModeUnlockPreset,
};

#[test]
fn test_safe_mode_locks_when_enabled_and_unlocks_until_expiry() {
    let mut state = SafeModeState::default();
    let t0 = Instant::now();

    assert!(!state.is_write_locked("dev", false, t0));
    assert!(state.is_write_locked("prod", true, t0));
    assert_eq!(state.remaining_unlock("prod", t0), None);

    let gen1 = state.unlock("prod".to_string(), SafeModeUnlockPreset::M5, t0);
    assert_eq!(gen1, 1);
    assert!(!state.is_write_locked("prod", true, t0));
    assert!(state.is_write_locked("other-prod", true, t0));
    assert_eq!(
        state.remaining_unlock("prod", t0 + Duration::from_secs(28)),
        Some(Duration::from_secs(272))
    );

    let at_expiry = t0 + Duration::from_secs(300);
    assert!(state.is_write_locked("prod", true, at_expiry));
    assert_eq!(state.expire_if_needed(at_expiry), Some("prod".to_string()));
    assert!(state.active_unlock.is_none());
    assert_eq!(state.expire_if_needed(at_expiry), None);
}

#[test]
fn test_safe_mode_auto_relocks_on_cluster_switch_and_disconnect() {
    let mut state = SafeModeState::default();
    let now = Instant::now();

    state.unlock("prod".to_string(), SafeModeUnlockPreset::M15, now);
    state.open_modal(
        "prod".to_string(),
        "Production".to_string(),
        Some("Delete Deployment".to_string()),
    );
    assert!(state.active_unlock.is_some());
    assert!(state.modal.is_some());

    // Switching to another cluster clears unlock & modal
    state.on_cluster_changed(Some("staging"));
    assert!(state.active_unlock.is_none());
    assert!(state.modal.is_none());

    // Disconnecting clears unlock & modal
    state.unlock("prod".to_string(), SafeModeUnlockPreset::M30, now);
    state.open_modal("prod".to_string(), "Production".to_string(), None);
    state.on_cluster_changed(None);
    assert!(state.active_unlock.is_none());
    assert!(state.modal.is_none());
}

#[test]
fn test_safe_mode_format_remaining_mm_ss() {
    assert_eq!(
        SafeModeState::format_remaining(Duration::from_secs(272)),
        "04:32"
    );
    assert_eq!(
        SafeModeState::format_remaining(Duration::from_secs(1)),
        "00:01"
    );
    assert_eq!(
        SafeModeState::format_remaining(Duration::from_millis(250)),
        "00:01"
    );
    assert_eq!(SafeModeState::format_remaining(Duration::ZERO), "00:00");
}

#[test]
fn test_cluster_bridge_command_mutation_classification() {
    let spec = DynamicResourceSpec {
        crd_name: "widgets.example.com".to_string(),
        group: "example.com".to_string(),
        version: "v1".to_string(),
        kind: "Widget".to_string(),
        plural: "widgets".to_string(),
        scope: CrdScope::Namespaced,
    };

    let mutating = vec![
        ClusterBridgeCommand::DeleteResource {
            cluster_id: "prod".to_string(),
            namespace: Some("default".to_string()),
            kind: "Pod".to_string(),
            name: "api-1".to_string(),
        },
        ClusterBridgeCommand::DeleteDynamicResource {
            cluster_id: "prod".to_string(),
            spec: spec.clone(),
            namespace: Some("default".to_string()),
            name: "w-1".to_string(),
        },
        ClusterBridgeCommand::ScaleWorkload {
            cluster_id: "prod".to_string(),
            namespace: "default".to_string(),
            kind: "Deployment".to_string(),
            name: "api".to_string(),
            replicas: 3,
        },
        ClusterBridgeCommand::UpdateWorkloadImage {
            cluster_id: "prod".to_string(),
            namespace: "default".to_string(),
            kind: "Deployment".to_string(),
            name: "api".to_string(),
            container_name: "app".to_string(),
            image: "nginx:1.27".to_string(),
        },
        ClusterBridgeCommand::RestartWorkload {
            cluster_id: "prod".to_string(),
            namespace: "default".to_string(),
            kind: "Deployment".to_string(),
            name: "api".to_string(),
        },
        ClusterBridgeCommand::RestartPod {
            cluster_id: "prod".to_string(),
            namespace: "default".to_string(),
            name: "api-1".to_string(),
        },
        ClusterBridgeCommand::TriggerCronJob {
            cluster_id: "prod".to_string(),
            namespace: "default".to_string(),
            name: "nightly".to_string(),
        },
        ClusterBridgeCommand::ExecuteBulkWorkloadAction {
            cluster_id: "prod".to_string(),
            kind: "Deployment".to_string(),
            action: BulkWorkloadActionKind::Redeploy,
            targets: vec![BulkActionTarget {
                kind: None,
                namespace: Some("default".to_string()),
                name: "api".to_string(),
            }],
        },
        ClusterBridgeCommand::ApplyResource {
            cluster_id: "prod".to_string(),
            request_id: 1,
            kind: "ConfigMap".to_string(),
            namespace: Some("default".to_string()),
            name: "cfg".to_string(),
            raw_json: serde_json::json!({}),
        },
        ClusterBridgeCommand::ApplyDynamicResource {
            cluster_id: "prod".to_string(),
            request_id: 2,
            spec,
            namespace: Some("default".to_string()),
            name: "w-1".to_string(),
            raw_json: serde_json::json!({}),
        },
        ClusterBridgeCommand::CreateResource {
            cluster_id: "prod".to_string(),
            request_id: 3,
            kind: "ConfigMap".to_string(),
            namespace: Some("default".to_string()),
            raw_json: serde_json::json!({}),
        },
        ClusterBridgeCommand::OpenPodTerminal {
            cluster_id: "prod".to_string(),
            session_id: "term-1".to_string(),
            namespace: "default".to_string(),
            pod: "api-1".to_string(),
            container: None,
            cols: 80,
            rows: 24,
        },
    ];

    assert_eq!(mutating.len(), 12);
    for cmd in &mutating {
        assert!(cmd.is_cluster_mutation(), "expected mutation: {cmd:?}");
        assert_eq!(cmd.mutation_cluster_id(), Some("prod"));
    }

    let allowed = vec![
        ClusterBridgeCommand::LoadContexts,
        ClusterBridgeCommand::SwitchCluster {
            cluster_id: "prod".to_string(),
            generation: 0,
        },
        ClusterBridgeCommand::DisconnectCluster { cluster_id: None, generation: 0 },
        ClusterBridgeCommand::LoadPods {
            cluster_id: "prod".to_string(),
            generation: 1,
        },
        ClusterBridgeCommand::OpenLocalTerminal {
            session_id: "local-1".to_string(),
            shell: None,
            cols: 80,
            rows: 24,
        },
        ClusterBridgeCommand::StartPortForward {
            cluster_id: "prod".to_string(),
            namespace: "default".to_string(),
            kind: "Service".to_string(),
            name: "api".to_string(),
            local_port: 8080,
            remote_port: 80,
        },
        ClusterBridgeCommand::SaveClusterCustomization {
            cluster_id: "prod".to_string(),
            customization: Default::default(),
        },
        ClusterBridgeCommand::DryRunApplyResource {
            cluster_id: "prod".to_string(),
            request_id: 10,
            kind: "ConfigMap".to_string(),
            namespace: Some("default".to_string()),
            name: "cfg".to_string(),
            raw_json: serde_json::json!({}),
        },
        ClusterBridgeCommand::DryRunCreateResource {
            cluster_id: "prod".to_string(),
            request_id: 11,
            kind: "ConfigMap".to_string(),
            namespace: Some("default".to_string()),
            raw_json: serde_json::json!({}),
        },
        ClusterBridgeCommand::DryRunApplyDynamicResource {
            cluster_id: "prod".to_string(),
            request_id: 12,
            spec: orbit_core::kubernetes::crds::DynamicResourceSpec {
                crd_name: "widgets.example.io".to_string(),
                group: "example.io".to_string(),
                version: "v1".to_string(),
                kind: "Widget".to_string(),
                plural: "widgets".to_string(),
                scope: orbit_core::kubernetes::crds::CrdScope::Namespaced,
            },
            namespace: Some("default".to_string()),
            name: "w-1".to_string(),
            raw_json: serde_json::json!({}),
        },
        ClusterBridgeCommand::Shutdown,
    ];

    for cmd in &allowed {
        assert!(!cmd.is_cluster_mutation(), "expected non-mutation: {cmd:?}");
        assert_eq!(cmd.mutation_cluster_id(), None);
    }
}

#[gpui::test]
fn test_shell_dry_run_preview_allowed_under_safe_mode_and_apply_gated(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::{AppContext as _, WindowAppearance};
    use orbit_core::config::OrbitConfig;
    use orbit_core::kubernetes::models::ClusterInfo;
    use orbit_core::kubernetes::yaml_diff::compute_yaml_diff;

    use crate::components::DryRunDiffStatus;
    use crate::navigation::EditTabTarget;
    use crate::theme::{AccentColor, OrbitTheme, SemanticColorsPreference, ThemeMode, UiStyle};
    use crate::views::edit::{EditSessionState, EditTabEntry, EditTabStatus};

    let theme = OrbitTheme::resolve(
        ThemeMode::Dark,
        UiStyle::Flat,
        AccentColor::Blue,
        SemanticColorsPreference::default(),
        WindowAppearance::Dark,
    );
    let (command_tx, mut command_rx) = tokio::sync::mpsc::unbounded_channel();

    let opened = cx.update(|cx| {
        orbit_ui::init(cx);
        crate::theme::ui_bridge::sync_ui_theme(&theme, cx);
        cx.set_global(theme.clone());
        crate::test_harness::open_test_window(gpui::WindowOptions::default(), cx, move |window, cx| {
            let config = OrbitConfig::default();
            cx.new(|cx| crate::OrbitShell::new_inner(&config, command_tx, None, window, cx))
        })
    });
    let Ok((_window, shell_entity)) = opened else {
        panic!("failed to open test window");
    };

    let target = EditTabTarget::new_edit("ConfigMap", Some("default".to_string()), "app-cfg");
    let raw = serde_json::json!({
        "apiVersion": "v1",
        "kind": "ConfigMap",
        "metadata": { "name": "app-cfg", "namespace": "default" },
        "data": { "k": "v1" }
    });
    let yaml = orbit_core::kubernetes::raw::format_raw_resource_yaml(&raw).expect("yaml");

    cx.update(|cx| {
        shell_entity.update(cx, |shell, cx| {
            shell.state.clusters = vec![ClusterInfo {
                id: "prod".to_string(),
                name: "prod".to_string(),
                status: "healthy".to_string(),
                alias: None,
                tags: Vec::new(),
                color: None,
                description: None,
                server_url: None,
                safe_mode: true,
            }];
            shell.state.active_cluster_id = Some("prod".to_string());

            let mut session = EditSessionState::new(target.clone(), 1);
            assert!(session.apply_loaded(1, raw.clone(), yaml));
            session.update_yaml_from_editor(
                "apiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: app-cfg\n  namespace: default\ndata:\n  k: v2\n".to_string(),
            );
            shell.edit_tabs.insert(
                target.clone(),
                EditTabEntry {
                    session,
                    entities: None,
                },
            );

            // Preview runs even while Safe Mode is locked; session remains Ready (not Saving).
            shell.submit_edit_tab_save(&target, cx);
            assert_eq!(
                shell
                    .edit_tabs
                    .get(&target)
                    .map(|e| e.session.status.clone()),
                Some(EditTabStatus::Ready)
            );
            let modal = shell.dry_run_diff_modal.as_ref().expect("modal opened");
            assert!(modal.is_validating());
            let req_id = modal.request_id;

            // Stale event does not populate modal.
            let diff = compute_yaml_diff("k: v1\n", "k: v2\n", false);
            assert!(
                !shell
                    .dry_run_diff_modal
                    .as_mut()
                    .expect("modal")
                    .apply_ready(req_id + 99, diff.clone())
            );
            assert!(shell.dry_run_diff_modal.as_ref().expect("modal").is_validating());

            // Matching request_id transitions modal to Ready.
            assert!(
                shell
                    .dry_run_diff_modal
                    .as_mut()
                    .expect("modal")
                    .apply_ready(req_id, diff)
            );
            assert!(matches!(
                shell.dry_run_diff_modal.as_ref().expect("modal").status,
                DryRunDiffStatus::Ready(_)
            ));

            // Confirming apply while Safe Mode is locked opens unlock modal and does NOT mutate.
            shell.confirm_dry_run_apply(cx);
            assert!(shell.safe_mode.modal.is_some());
            assert_eq!(
                shell.desired_active_dialog(),
                Some(crate::shell::dialog::ActiveShellDialog::SafeModeUnlock)
            );
            assert_eq!(
                shell
                    .edit_tabs
                    .get(&target)
                    .map(|e| e.session.status.clone()),
                Some(EditTabStatus::Ready)
            );
        });
    });

    let cmd = command_rx.try_recv().expect("dry-run command dispatched");
    assert!(matches!(
        cmd,
        ClusterBridgeCommand::DryRunApplyResource { .. }
    ));
    assert!(
        command_rx.try_recv().is_err(),
        "no mutating ApplyResource should have been dispatched under Safe Mode"
    );
}

#[gpui::test]
fn test_shell_safe_mode_toggle_dispatch_guard_and_relock_lifecycle(cx: &mut gpui::TestAppContext) {
    use gpui::{AppContext as _, WindowAppearance};
    use orbit_core::config::OrbitConfig;
    use orbit_core::kubernetes::models::ClusterInfo;

    use crate::theme::{AccentColor, OrbitTheme, SemanticColorsPreference, ThemeMode, UiStyle};

    let theme = OrbitTheme::resolve(
        ThemeMode::Dark,
        UiStyle::Flat,
        AccentColor::Blue,
        SemanticColorsPreference::default(),
        WindowAppearance::Dark,
    );
    let (command_tx, mut command_rx) = tokio::sync::mpsc::unbounded_channel();

    let opened = cx.update(|cx| {
        orbit_ui::init(cx);
        crate::theme::ui_bridge::sync_ui_theme(&theme, cx);
        cx.set_global(theme.clone());
        crate::test_harness::open_test_window(gpui::WindowOptions::default(), cx, move |window, cx| {
            let config = OrbitConfig::default();
            cx.new(|cx| crate::OrbitShell::new_inner(&config, command_tx, None, window, cx))
        })
    });
    let Ok((_window, shell_entity)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        shell_entity.update(cx, |shell, cx| {
            shell.state.clusters = vec![
                ClusterInfo {
                    id: "prod".to_string(),
                    name: "prod".to_string(),
                    status: "healthy".to_string(),
                    alias: Some("Production EKS".to_string()),
                    tags: vec!["tier-0".to_string()],
                    color: Some("#ef4444".to_string()),
                    description: Some("Primary prod".to_string()),
                    server_url: Some("https://prod.example.com:6443".to_string()),
                    safe_mode: false,
                },
                ClusterInfo {
                    id: "staging".to_string(),
                    name: "staging".to_string(),
                    status: "offline".to_string(),
                    alias: None,
                    tags: Vec::new(),
                    color: None,
                    description: None,
                    server_url: None,
                    safe_mode: false,
                },
            ];
            shell.state.active_cluster_id = Some("prod".to_string());

            // 1. Toggle Safe Mode ON preserves existing customization fields
            shell.toggle_cluster_safe_mode("prod", true, cx);
            assert!(shell.is_active_cluster_safe_mode());
            assert!(shell.is_cluster_write_locked("prod"));

            // 2. While locked, dispatch_command drops mutations
            shell.dispatch_command(ClusterBridgeCommand::DeleteResource {
                cluster_id: "prod".to_string(),
                namespace: Some("default".to_string()),
                kind: "Deployment".to_string(),
                name: "api".to_string(),
            });

            // 3. guard_safe_mode_action blocks and opens unlock modal with action context
            assert!(!shell.guard_safe_mode_action("Delete Deployment \"api\"", cx));
            assert_eq!(
                shell
                    .safe_mode
                    .modal
                    .as_ref()
                    .and_then(|m| m.blocked_action.as_deref()),
                Some("Delete Deployment \"api\"")
            );

            // 4. Confirm unlock allows mutations through dispatch_command
            shell.select_safe_mode_unlock_preset(SafeModeUnlockPreset::M15, cx);
            shell.confirm_safe_mode_unlock(cx);
            assert!(!shell.is_cluster_write_locked("prod"));
            assert!(shell.safe_mode.modal.is_none());

            shell.dispatch_command(ClusterBridgeCommand::DeleteResource {
                cluster_id: "prod".to_string(),
                namespace: Some("default".to_string()),
                kind: "Deployment".to_string(),
                name: "api".to_string(),
            });

            // 5. Switching cluster re-locks immediately
            shell.select_cluster("staging", cx);
            assert!(shell.safe_mode.active_unlock.is_none());

            // 6. Disconnecting re-locks immediately
            shell.state.active_cluster_id = Some("prod".to_string());
            shell.open_active_cluster_safe_mode_unlock_modal(cx);
            shell.confirm_safe_mode_unlock(cx);
            assert!(!shell.is_cluster_write_locked("prod"));
            shell.disconnect_cluster(cx);
            assert!(shell.safe_mode.active_unlock.is_none());
        });
    });

    let mut saved_preserved = false;
    let mut delete_count = 0usize;
    while let Ok(cmd) = command_rx.try_recv() {
        match cmd {
            ClusterBridgeCommand::SaveClusterCustomization {
                cluster_id,
                customization,
            } if cluster_id == "prod"
                && customization.safe_mode
                && customization.alias.as_deref() == Some("Production EKS")
                && customization.tags == vec!["tier-0".to_string()]
                && customization.color.as_deref() == Some("#ef4444")
                && customization.description.as_deref() == Some("Primary prod") =>
            {
                saved_preserved = true;
            }
            ClusterBridgeCommand::DeleteResource { .. } => {
                delete_count += 1;
            }
            _ => {}
        }
    }
    assert!(
        saved_preserved,
        "toggle_cluster_safe_mode must preserve existing customization metadata"
    );
    assert_eq!(
        delete_count, 1,
        "only the post-unlock DeleteResource should reach the bridge"
    );
}

#[gpui::test]
fn test_safe_mode_unlock_dialog_layout_and_keyboard_flow(cx: &mut gpui::TestAppContext) {
    use gpui::{AppContext as _, WindowAppearance};
    use orbit_core::config::OrbitConfig;
    use orbit_core::kubernetes::models::ClusterInfo;

    use crate::shell::dialog::{ActiveShellDialog, dialog_layout_spec};
    use crate::theme::{AccentColor, OrbitTheme, SemanticColorsPreference, ThemeMode, UiStyle};

    let spec = dialog_layout_spec(ActiveShellDialog::SafeModeUnlock);
    assert_eq!(spec.width_px, 420.0);
    assert!(spec.centered);
    assert_eq!(spec.margin_top_px, None);

    let theme = OrbitTheme::resolve(
        ThemeMode::Dark,
        UiStyle::Flat,
        AccentColor::Blue,
        SemanticColorsPreference::default(),
        WindowAppearance::Dark,
    );
    let (command_tx, _command_rx) = tokio::sync::mpsc::unbounded_channel();

    let opened = cx.update(|cx| {
        orbit_ui::init(cx);
        crate::theme::ui_bridge::sync_ui_theme(&theme, cx);
        cx.set_global(theme.clone());
        crate::test_harness::open_test_window(gpui::WindowOptions::default(), cx, move |window, cx| {
            let config = OrbitConfig::default();
            cx.new(|cx| crate::OrbitShell::new_inner(&config, command_tx, None, window, cx))
        })
    });
    let Ok((window, shell_entity)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            shell_entity.update(cx, |shell, cx| {
                shell.state.clusters = vec![ClusterInfo {
                    id: "prod".to_string(),
                    name: "prod".to_string(),
                    status: "healthy".to_string(),
                    alias: None,
                    tags: Vec::new(),
                    color: None,
                    description: None,
                    server_url: None,
                    safe_mode: true,
                }];
                shell.state.active_cluster_id = Some("prod".to_string());

                // Trigger unlock modal and verify Escape dismisses while remaining locked
                assert!(!shell.guard_safe_mode_action("Scale Deployment \"api\"", cx));
                assert_eq!(
                    shell.desired_active_dialog(),
                    Some(ActiveShellDialog::SafeModeUnlock)
                );
                shell.dismiss_dialog_state(ActiveShellDialog::SafeModeUnlock, window, cx);
                assert_eq!(shell.desired_active_dialog(), None);
                assert!(shell.is_cluster_write_locked("prod"));

                // Re-open, switch preset, and confirm via Enter action
                shell.open_active_cluster_safe_mode_unlock_modal(cx);
                shell.select_safe_mode_unlock_preset(SafeModeUnlockPreset::M30, cx);
                shell.handle_dialog_confirm_action(ActiveShellDialog::SafeModeUnlock, window, cx);
                assert_eq!(shell.desired_active_dialog(), None);
                assert!(!shell.is_cluster_write_locked("prod"));

                // TOCTOU guard: opening a scale modal while unlocked, then re-locking before submit
                // must open SafeModeUnlock without dispatching or applying optimistic state.
                shell.open_scale_modal("Deployment", "default", "api", 2, window, cx);
                assert_eq!(
                    shell.desired_active_dialog(),
                    Some(ActiveShellDialog::WorkloadScale)
                );
                if let crate::components::WorkloadActionDialogState::Scale(scale) =
                    &mut shell.workload_action_modal.dialog
                {
                    scale.input_value = "5".to_string();
                }
                shell.lock_safe_mode_now(cx);
                shell.submit_workload_action_modal(cx);
                assert_eq!(
                    shell.desired_active_dialog(),
                    Some(ActiveShellDialog::SafeModeUnlock)
                );
                assert_eq!(
                    shell
                        .safe_mode
                        .modal
                        .as_ref()
                        .and_then(|m| m.blocked_action.as_deref()),
                    Some("Scale Deployment \"api\"")
                );
            });
        });
    });
}

#[test]
fn test_safe_mode_chrome_presentation_labels() {
    use crate::state::{format_sidebar_safe_mode_subtitle, format_titlebar_safe_mode_label};

    assert_eq!(format_titlebar_safe_mode_label(None), "PROD · Safe Mode");
    assert_eq!(
        format_titlebar_safe_mode_label(Some(Duration::from_secs(272))),
        "PROD · 04:32"
    );

    assert_eq!(format_sidebar_safe_mode_subtitle(None), "Safe Mode");
    assert_eq!(
        format_sidebar_safe_mode_subtitle(Some(Duration::from_secs(272))),
        "Unlocked · 04:32"
    );
}

#[gpui::test]
fn test_safe_mode_lock_closes_pod_exec_and_blocks_terminal_input(cx: &mut gpui::TestAppContext) {
    use gpui::{AppContext as _, WindowAppearance};
    use orbit_core::config::OrbitConfig;
    use orbit_core::kubernetes::models::ClusterInfo;

    use crate::theme::{AccentColor, OrbitTheme, SemanticColorsPreference, ThemeMode, UiStyle};

    let theme = OrbitTheme::resolve(
        ThemeMode::Dark,
        UiStyle::Flat,
        AccentColor::Blue,
        SemanticColorsPreference::default(),
        WindowAppearance::Dark,
    );
    let (command_tx, mut command_rx) = tokio::sync::mpsc::unbounded_channel();

    let opened = cx.update(|cx| {
        orbit_ui::init(cx);
        crate::theme::ui_bridge::sync_ui_theme(&theme, cx);
        cx.set_global(theme.clone());
        crate::test_harness::open_test_window(gpui::WindowOptions::default(), cx, move |window, cx| {
            let config = OrbitConfig::default();
            cx.new(|cx| crate::OrbitShell::new_inner(&config, command_tx, None, window, cx))
        })
    });
    let Ok((_window, shell_entity)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        shell_entity.update(cx, |shell, cx| {
            shell.state.clusters = vec![ClusterInfo {
                id: "prod".to_string(),
                name: "prod".to_string(),
                status: "healthy".to_string(),
                alias: None,
                tags: Vec::new(),
                color: None,
                description: None,
                server_url: Some("https://127.0.0.1:6443".to_string()),
                safe_mode: true,
            }];
            shell.state.active_cluster_id = Some("prod".to_string());
            shell.safe_mode.unlock("prod".to_string(), SafeModeUnlockPreset::M5, Instant::now());
            let pod_sess_1 = shell.terminal.update(cx, |store, _cx| {
                store.state.create_pod_session(
                    "prod".to_string(),
                    "default".to_string(),
                    "api-0".to_string(),
                    Some("app".to_string()),
                    80,
                    24,
                )
            });

            // Re-locking must close open PodExec sessions and emit CloseTerminal
            shell.lock_safe_mode_now(cx);
            assert!(matches!(
                command_rx.try_recv(),
                Ok(ClusterBridgeCommand::CloseTerminal { session_id }) if session_id == pod_sess_1
            ));
            assert!(shell.terminal.read(cx).state.sessions.is_empty());

            // A PodExec session that exists while locked must reject SendTerminalInput
            shell.terminal.update(cx, |store, _cx| {
                store.state.create_pod_session(
                    "prod".to_string(),
                    "default".to_string(),
                    "api-0".to_string(),
                    Some("app".to_string()),
                    80,
                    24,
                );
            });
            shell.send_terminal_input(b"id\n".to_vec(), cx);
            assert!(command_rx.try_recv().is_err());

            // Local shell input remains allowed while cluster is locked
            let local_1 = shell.terminal.update(cx, |store, _cx| {
                store.state.create_local_session(Some("bash".to_string()), 80, 24)
            });
            shell.send_terminal_input(b"ls\n".to_vec(), cx);
            assert!(matches!(
                command_rx.try_recv(),
                Ok(ClusterBridgeCommand::SendTerminalInput { session_id, .. }) if session_id == local_1
            ));
        });
    });
}

#[gpui::test]
fn test_node_cordon_uncordon_and_drain_blocked_when_safe_mode_locked(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::{AppContext as _, WindowAppearance};
    use orbit_core::config::OrbitConfig;
    use orbit_core::kubernetes::models::ClusterInfo;

    use crate::theme::{AccentColor, OrbitTheme, SemanticColorsPreference, ThemeMode, UiStyle};

    let theme = OrbitTheme::resolve(
        ThemeMode::Dark,
        UiStyle::Flat,
        AccentColor::Blue,
        SemanticColorsPreference::default(),
        WindowAppearance::Dark,
    );
    let (command_tx, mut command_rx) = tokio::sync::mpsc::unbounded_channel();

    let opened = cx.update(|cx| {
        orbit_ui::init(cx);
        crate::theme::ui_bridge::sync_ui_theme(&theme, cx);
        cx.set_global(theme.clone());
        crate::test_harness::open_test_window(gpui::WindowOptions::default(), cx, move |window, cx| {
            let config = OrbitConfig::default();
            cx.new(|cx| crate::OrbitShell::new_inner(&config, command_tx, None, window, cx))
        })
    });
    let Ok((window, shell_entity)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            shell_entity.update(cx, |shell, cx| {
                shell.state.clusters = vec![ClusterInfo {
                    id: "prod".to_string(),
                    name: "prod".to_string(),
                    status: "healthy".to_string(),
                    alias: None,
                    tags: Vec::new(),
                    color: None,
                    description: None,
                    server_url: Some("https://prod.example.com:6443".to_string()),
                    safe_mode: true,
                }];
                shell.state.active_cluster_id = Some("prod".to_string());

                shell.open_cordon_confirm_modal("worker-01".to_string(), window, cx);
                assert!(shell.safe_mode.modal.is_some());
                assert!(!shell.workload_action_modal.is_open());
                shell.safe_mode.close_modal();

                shell.open_uncordon_confirm_modal("worker-01".to_string(), window, cx);
                assert!(shell.safe_mode.modal.is_some());
                assert!(!shell.workload_action_modal.is_open());
                shell.safe_mode.close_modal();

                shell.open_node_drain_modal(
                    "worker-01".to_string(),
                    "Ready".to_string(),
                    10,
                    window,
                    cx,
                );
                assert!(shell.safe_mode.modal.is_some());
                assert!(shell.node_drain_modal.is_none());
                assert!(command_rx.try_recv().is_err());
            });
        });
    });
}

#[gpui::test]
fn test_node_cordon_uncordon_submit_dispatches_bridge_commands_when_unlocked(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::{AppContext as _, WindowAppearance};
    use orbit_core::config::OrbitConfig;
    use orbit_core::kubernetes::models::ClusterInfo;

    use crate::theme::{AccentColor, OrbitTheme, SemanticColorsPreference, ThemeMode, UiStyle};

    let theme = OrbitTheme::resolve(
        ThemeMode::Dark,
        UiStyle::Flat,
        AccentColor::Blue,
        SemanticColorsPreference::default(),
        WindowAppearance::Dark,
    );
    let (command_tx, mut command_rx) = tokio::sync::mpsc::unbounded_channel();

    let opened = cx.update(|cx| {
        orbit_ui::init(cx);
        crate::theme::ui_bridge::sync_ui_theme(&theme, cx);
        cx.set_global(theme.clone());
        crate::test_harness::open_test_window(gpui::WindowOptions::default(), cx, move |window, cx| {
            let config = OrbitConfig::default();
            cx.new(|cx| crate::OrbitShell::new_inner(&config, command_tx, None, window, cx))
        })
    });
    let Ok((window, shell_entity)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            shell_entity.update(cx, |shell, cx| {
                shell.state.clusters = vec![ClusterInfo {
                    id: "dev".to_string(),
                    name: "dev".to_string(),
                    status: "healthy".to_string(),
                    alias: None,
                    tags: Vec::new(),
                    color: None,
                    description: None,
                    server_url: Some("https://dev.example.com:6443".to_string()),
                    safe_mode: false,
                }];
                shell.state.active_cluster_id = Some("dev".to_string());

                shell.open_cordon_confirm_modal("worker-01".to_string(), window, cx);
                assert!(shell.workload_action_modal.is_open());
                shell.submit_workload_action_modal(cx);
                assert!(matches!(
                    command_rx.try_recv(),
                    Ok(ClusterBridgeCommand::CordonNode { cluster_id, name })
                        if cluster_id == "dev" && name == "worker-01"
                ));

                shell.open_uncordon_confirm_modal("worker-01".to_string(), window, cx);
                assert!(shell.workload_action_modal.is_open());
                shell.submit_workload_action_modal(cx);
                assert!(matches!(
                    command_rx.try_recv(),
                    Ok(ClusterBridgeCommand::UncordonNode { cluster_id, name })
                        if cluster_id == "dev" && name == "worker-01"
                ));
            });
        });
    });
}

#[gpui::test]
fn test_node_drain_modal_streams_progress_ignores_stale_drain_id_and_cancels(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::{AppContext as _, WindowAppearance};
    use orbit_core::config::OrbitConfig;
    use orbit_core::kubernetes::models::ClusterInfo;
    use orbit_core::kubernetes::nodes::{DrainPhase, DrainProgressUpdate, DrainReport};

    use crate::theme::{AccentColor, OrbitTheme, SemanticColorsPreference, ThemeMode, UiStyle};

    let theme = OrbitTheme::resolve(
        ThemeMode::Dark,
        UiStyle::Flat,
        AccentColor::Blue,
        SemanticColorsPreference::default(),
        WindowAppearance::Dark,
    );
    let (command_tx, mut command_rx) = tokio::sync::mpsc::unbounded_channel();

    let opened = cx.update(|cx| {
        orbit_ui::init(cx);
        crate::theme::ui_bridge::sync_ui_theme(&theme, cx);
        cx.set_global(theme.clone());
        crate::test_harness::open_test_window(gpui::WindowOptions::default(), cx, move |window, cx| {
            let config = OrbitConfig::default();
            cx.new(|cx| crate::OrbitShell::new_inner(&config, command_tx, None, window, cx))
        })
    });
    let Ok((window, shell_entity)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            shell_entity.update(cx, |shell, cx| {
                shell.state.clusters = vec![ClusterInfo {
                    id: "dev".to_string(),
                    name: "dev".to_string(),
                    status: "healthy".to_string(),
                    alias: None,
                    tags: Vec::new(),
                    color: None,
                    description: None,
                    server_url: Some("https://dev.example.com:6443".to_string()),
                    safe_mode: false,
                }];
                shell.state.active_cluster_id = Some("dev".to_string());
                shell.resources.nodes.reset_for_cluster("dev");
                shell.resources.pods.reset_for_cluster("dev");

                shell.open_node_drain_modal(
                    "worker-01".to_string(),
                    "Ready".to_string(),
                    4,
                    window,
                    cx,
                );
                assert_eq!(
                    shell.desired_active_dialog(),
                    Some(crate::shell::dialog::ActiveShellDialog::NodeDrain)
                );

                shell.submit_node_drain_modal(cx);
                let drain_id = match command_rx.try_recv() {
                    Ok(ClusterBridgeCommand::DrainNode {
                        cluster_id,
                        drain_id,
                        name,
                        ..
                    }) => {
                        assert_eq!(cluster_id, "dev");
                        assert_eq!(name, "worker-01");
                        drain_id
                    }
                    other => panic!("expected DrainNode command, got {other:?}"),
                };
                assert!(
                    !shell.can_dismiss_dialog(crate::shell::dialog::ActiveShellDialog::NodeDrain)
                );

                // Stale drain_id must be ignored
                shell.handle_node_drain_progress(
                    "dev",
                    drain_id + 99,
                    &DrainProgressUpdate {
                        phase: DrainPhase::Evicting,
                        cordoned: true,
                        total_evictable: 2,
                        evicted_count: 2,
                        skipped_count: 0,
                        failed_count: 0,
                        retrying_count: 0,
                        pods: Vec::new(),
                        message: None,
                    },
                    cx,
                );
                assert_eq!(
                    shell.node_drain_modal.as_ref().expect("modal").progress_pct(),
                    0.0
                );

                // Matching drain_id updates live progress
                shell.handle_node_drain_progress(
                    "dev",
                    drain_id,
                    &DrainProgressUpdate {
                        phase: DrainPhase::Evicting,
                        cordoned: true,
                        total_evictable: 2,
                        evicted_count: 1,
                        skipped_count: 0,
                        failed_count: 0,
                        retrying_count: 0,
                        pods: Vec::new(),
                        message: None,
                    },
                    cx,
                );
                assert_eq!(
                    shell.node_drain_modal.as_ref().expect("modal").progress_pct(),
                    50.0
                );

                // Cancel dispatches CancelNodeDrain
                shell.cancel_node_drain_modal(cx);
                assert!(matches!(
                    command_rx.try_recv(),
                    Ok(ClusterBridgeCommand::CancelNodeDrain { drain_id: id }) if id == drain_id
                ));

                // Finished keeps modal open with summary and triggers refresh
                shell.handle_node_drain_finished(
                    "dev",
                    drain_id,
                    &DrainReport {
                        node_name: "worker-01".to_string(),
                        cordoned: true,
                        cancelled: true,
                        evicted: 1,
                        skipped: 0,
                        failed: 0,
                        pods: Vec::new(),
                        error: Some("Drain cancelled by user.".to_string()),
                    },
                    cx,
                );
                assert!(
                    shell
                        .node_drain_modal
                        .as_ref()
                        .expect("modal")
                        .is_finished()
                );
                assert!(
                    shell.can_dismiss_dialog(crate::shell::dialog::ActiveShellDialog::NodeDrain)
                );
                let mut saw_nodes_refresh = false;
                let mut saw_pods_refresh = false;
                while let Ok(cmd) = command_rx.try_recv() {
                    match cmd {
                        ClusterBridgeCommand::LoadNodes { .. } => saw_nodes_refresh = true,
                        ClusterBridgeCommand::LoadPods { .. } => saw_pods_refresh = true,
                        _ => {}
                    }
                }
                assert!(saw_nodes_refresh, "expected LoadNodes refresh");
                assert!(saw_pods_refresh, "expected LoadPods refresh");
            });
        });
    });
}
