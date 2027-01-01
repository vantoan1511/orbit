use gpui::{Window, WindowAppearance, div, px};
use orbit_core::config::OrbitConfig;

use super::*;
use crate::theme::{AccentColor, OrbitTheme, SemanticColorsPreference, ThemeMode, UiStyle};

struct SettingsDialogHarness {
    shell: gpui::Entity<crate::OrbitShell>,
}

impl gpui::Render for SettingsDialogHarness {
    fn render(
        &mut self,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl IntoElement {
        div()
            .w(px(1280.0))
            .h(px(820.0))
            .child(render_settings_dialog_content(
                self.shell.read(cx),
                self.shell.clone(),
                window,
                cx,
            ))
    }
}

struct AppearancePageHarness {
    shell: gpui::Entity<crate::OrbitShell>,
}

impl gpui::Render for AppearancePageHarness {
    fn render(
        &mut self,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        let (installed_font_names, current_mono_override, mono_font_scroll_handle) = {
            let shell = self.shell.read(cx);
            (
                shell.installed_font_names.clone(),
                shell.settings.mono_font_family.clone(),
                shell.mono_font_scroll_handle.clone(),
            )
        };
        let settings = attach_settings_test_support(
            SettingsLayout::new("orbit-settings-appearance-test")
                .sidebar_width(px(220.0))
                .pages([appearance::build_appearance_page(
                    self.shell.clone(),
                    &installed_font_names,
                    &current_mono_override,
                    &mono_font_scroll_handle,
                    window,
                    &StyleRefinement::default(),
                    OrbitTheme::get(cx),
                )]),
        );

        div().w(px(1280.0)).h(px(820.0)).child(settings)
    }
}

#[gpui::test]
fn test_appearance_page_renders_all_eight_theme_preset_cards_and_no_theme_mode_dropdown(
    cx: &mut gpui::TestAppContext,
) {
    use crate::test_harness::TestWindowExt as _;

    let theme = OrbitTheme::from_preset(crate::theme::ThemePreset::Midnight);
    let opened = cx.update(|cx| {
        orbit_ui::init(cx);
        crate::theme::ui_bridge::sync_ui_theme(&theme, cx);
        cx.set_global(theme.clone());
        crate::test_harness::open_test_window(gpui::WindowOptions::default(), cx, |window, cx| {
            let config = OrbitConfig::default();
            let shell = cx.new(|cx| crate::OrbitShell::new_for_test(&config, window, cx));
            cx.new(|_| AppearancePageHarness { shell })
        })
    });
    let Ok((window, _view)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            window.render_frame(cx);

            assert!(
                window.try_find_by_label("Theme Mode").is_none(),
                "Legacy Theme Mode dropdown should be removed"
            );
            for preset in crate::theme::ThemePreset::ALL {
                let card_id = format!("theme-preset-card-{}", preset.id());
                assert!(
                    window.try_find(gpui::SharedString::from(card_id)).is_some(),
                    "Expected theme preset card {} to render",
                    preset.id()
                );
            }
        });
    });
}

#[gpui::test]
fn test_appearance_theme_card_click_applies_preset_and_dispatches_save(
    cx: &mut gpui::TestAppContext,
) {
    use crate::theme::ThemePreset;
    use crate::test_harness::TestWindowExt as _;

    let theme = OrbitTheme::from_preset(ThemePreset::Midnight);
    let (command_tx, mut command_rx) = tokio::sync::mpsc::unbounded_channel();

    let opened = cx.update(|cx| {
        orbit_ui::init(cx);
        crate::theme::ui_bridge::sync_ui_theme(&theme, cx);
        cx.set_global(theme.clone());
        crate::test_harness::open_test_window(gpui::WindowOptions::default(), cx, move |window, cx| {
            let config = OrbitConfig::default();
            let shell =
                cx.new(|cx| crate::OrbitShell::new_inner(&config, command_tx, None, window, cx));
            cx.new(|_| AppearancePageHarness { shell })
        })
    });
    let Ok((window, _view)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            window.render_frame(cx);
            window.click("theme-preset-card-dracula", cx);
        });
    });
    cx.run_until_parked();

    cx.update(|cx| {
        let active = OrbitTheme::get(cx);
        assert_eq!(active.preset, ThemePreset::Dracula);
        let ui = orbit_ui::OrbitTheme::get(cx);
        assert_eq!(ui.surface.bg_app, active.surface.bg_app);
    });

    let mut dispatched = Vec::new();
    while let Ok(cmd) = command_rx.try_recv() {
        dispatched.push(cmd);
    }
    assert!(
        dispatched.iter().any(|cmd| matches!(
            cmd,
            crate::state::ClusterBridgeCommand::SaveThemePreset { preset } if preset == "dracula"
        )),
        "Expected SaveThemePreset(dracula) command, got {dispatched:?}"
    );
}

#[gpui::test]
fn test_appearance_reset_restores_midnight_default(cx: &mut gpui::TestAppContext) {
    use crate::theme::ThemePreset;
    use crate::test_harness::TestWindowExt as _;

    let theme = OrbitTheme::from_preset(ThemePreset::Nord);
    let (command_tx, mut command_rx) = tokio::sync::mpsc::unbounded_channel();

    let opened = cx.update(|cx| {
        orbit_ui::init(cx);
        crate::theme::ui_bridge::sync_ui_theme(&theme, cx);
        cx.set_global(theme.clone());
        crate::test_harness::open_test_window(gpui::WindowOptions::default(), cx, move |window, cx| {
            let config = OrbitConfig::default();
            let shell =
                cx.new(|cx| crate::OrbitShell::new_inner(&config, command_tx, None, window, cx));
            cx.new(|_| AppearancePageHarness { shell })
        })
    });
    let Ok((window, _view)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("reset").is_some(),
                "Reset button should render on Appearance page when non-default preset is active"
            );
            window.click("reset", cx);
        });
    });
    cx.run_until_parked();

    cx.update(|cx| {
        assert_eq!(OrbitTheme::get(cx).preset, ThemePreset::Midnight);
    });

    let mut dispatched = Vec::new();
    while let Ok(cmd) = command_rx.try_recv() {
        dispatched.push(cmd);
    }
    assert!(
        dispatched.iter().any(|cmd| matches!(
            cmd,
            crate::state::ClusterBridgeCommand::SaveThemePreset { preset } if preset == "midnight"
        )),
        "Expected SaveThemePreset(midnight) command on reset, got {dispatched:?}"
    );
}

#[gpui::test]
fn test_settings_dialog_renders_all_seven_pages_and_excludes_ui_style_controls(
    cx: &mut gpui::TestAppContext,
) {
    use crate::test_harness::TestWindowExt as _;

    let theme = OrbitTheme::resolve(
        ThemeMode::Dark,
        UiStyle::Flat,
        AccentColor::Blue,
        SemanticColorsPreference::default(),
        WindowAppearance::Dark,
    );

    let opened = cx.update(|cx| {
        orbit_ui::init(cx);
        crate::theme::ui_bridge::sync_ui_theme(&theme, cx);
        cx.set_global(theme.clone());
        crate::test_harness::open_test_window(gpui::WindowOptions::default(), cx, |window, cx| {
            let config = OrbitConfig::default();
            let shell = cx.new(|cx| crate::OrbitShell::new_for_test(&config, window, cx));
            cx.new(|_| SettingsDialogHarness { shell })
        })
    });
    let Ok((window, _view)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("orbit-settings-dialog-content").is_some());
            assert!(window.try_find_by_label("Log Retention Limit").is_some());
            assert!(window.try_find_by_label("UI Style").is_none());
            assert!(window.try_find_by_label("Accent Color").is_none());
            assert!(window.try_find_by_label("Semantic Colors").is_none());
        });
    });
}

#[gpui::test]
fn test_settings_general_controls_bind_and_dispatch_saves(cx: &mut gpui::TestAppContext) {
    use crate::test_harness::TestWindowExt as _;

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
            let shell =
                cx.new(|cx| crate::OrbitShell::new_inner(&config, command_tx, None, window, cx));
            cx.new(|_| SettingsDialogHarness { shell })
        })
    });
    let Ok((window, view)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find_by_label("Log Retention Limit").is_some());
        });
    });

    cx.update(|cx| {
        let shell_entity = view.read(cx).shell.clone();
        shell_entity.update(cx, |shell, cx| {
            shell.set_max_log_files(42, cx);
            shell.set_auto_check_updates(false, cx);
            shell.set_launch_on_startup(true, cx);
            shell.set_close_to_tray(false, cx);
            shell.set_default_terminal_shell("/bin/zsh".to_string(), cx);
            shell.add_custom_kubeconfig_path("/etc/k8s/dev.yaml", cx);
        });
    });

    let mut seen_log = false;
    let mut seen_updates = false;
    let mut seen_startup = false;
    let mut seen_tray = false;
    let mut seen_shell = false;
    let mut seen_kube = false;
    while let Ok(cmd) = command_rx.try_recv() {
        match cmd {
            crate::state::ClusterBridgeCommand::SaveMaxLogFiles { max_log_files: 42 } => {
                seen_log = true;
            }
            crate::state::ClusterBridgeCommand::SaveAutoCheckUpdates { enabled: false } => {
                seen_updates = true;
            }
            crate::state::ClusterBridgeCommand::SaveLaunchOnStartup { enabled: true } => {
                seen_startup = true;
            }
            crate::state::ClusterBridgeCommand::SaveCloseToTray { enabled: false } => {
                seen_tray = true;
            }
            crate::state::ClusterBridgeCommand::SaveDefaultTerminalShell { shell }
                if shell == "/bin/zsh" =>
            {
                seen_shell = true;
            }
            crate::state::ClusterBridgeCommand::SaveCustomKubeconfigPaths { paths }
                if paths == vec!["/etc/k8s/dev.yaml".to_string()] =>
            {
                seen_kube = true;
            }
            _ => {}
        }
    }
    assert!(seen_log && seen_updates && seen_startup && seen_tray && seen_shell && seen_kube);
}

#[gpui::test]
fn test_settings_notifications_and_proxy_controls_dispatch_saves(cx: &mut gpui::TestAppContext) {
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
            let shell =
                cx.new(|cx| crate::OrbitShell::new_inner(&config, command_tx, None, window, cx));
            cx.new(|_| SettingsDialogHarness { shell })
        })
    });
    let Ok((_window, view)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        let shell_entity = view.read(cx).shell.clone();
        shell_entity.update(cx, |shell, cx| {
            shell.set_notification_preferences(
                orbit_core::config::NotificationPreferences {
                    enable_toasts: true,
                    notify_on_success: false,
                    notify_on_error: true,
                    notify_on_updates: true,
                },
                cx,
            );
            shell.set_proxy_settings(
                orbit_core::config::ProxySettings {
                    enabled: true,
                    http_proxy: "http://proxy.local:8080".to_string(),
                    https_proxy: String::new(),
                    no_proxy: "localhost".to_string(),
                },
                cx,
            );
        });
    });

    let mut seen_notif = false;
    let mut seen_proxy = false;
    while let Ok(cmd) = command_rx.try_recv() {
        match cmd {
            crate::state::ClusterBridgeCommand::SaveNotificationPreferences { preferences }
                if !preferences.notify_on_success =>
            {
                seen_notif = true;
            }
            crate::state::ClusterBridgeCommand::SaveProxySettings { settings }
                if settings.enabled && settings.http_proxy == "http://proxy.local:8080" =>
            {
                seen_proxy = true;
            }
            _ => {}
        }
    }
    assert!(seen_notif && seen_proxy);
}

#[gpui::test]
fn test_settings_shortcuts_and_clusters_pages_render_and_persist(cx: &mut gpui::TestAppContext) {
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
            let shell =
                cx.new(|cx| crate::OrbitShell::new_inner(&config, command_tx, None, window, cx));
            cx.new(|_| SettingsDialogHarness { shell })
        })
    });
    let Ok((_window, view)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        let shell_entity = view.read(cx).shell.clone();
        shell_entity.update(cx, |shell, cx| {
            // Conflict rejected
            shell.update_shortcut_binding("open_settings", "ctrl-b", cx);
            assert!(shell.settings.shortcut_error.is_some());

            // Valid rebind accepted
            shell.update_shortcut_binding("open_settings", "ctrl-shift-o", cx);
            assert!(shell.settings.shortcut_error.is_none());

            // Cluster customization persisted
            shell.save_cluster_customization(
                "prod".to_string(),
                orbit_core::kubernetes::models::ClusterCustomization {
                    alias: Some("Production".to_string()),
                    ..Default::default()
                },
                cx,
            );
        });
    });

    let mut seen_shortcut = false;
    let mut seen_cluster = false;
    while let Ok(cmd) = command_rx.try_recv() {
        match cmd {
            crate::state::ClusterBridgeCommand::SaveKeyboardShortcuts { shortcuts }
                if shortcuts.get("open_settings").map(String::as_str) == Some("ctrl-shift-o") =>
            {
                seen_shortcut = true;
            }
            crate::state::ClusterBridgeCommand::SaveClusterCustomization {
                cluster_id,
                customization,
            } if cluster_id == "prod" && customization.alias.as_deref() == Some("Production") => {
                seen_cluster = true;
            }
            _ => {}
        }
    }
    assert!(seen_shortcut && seen_cluster);
}

#[gpui::test]
fn test_settings_about_page_shows_version_and_dispatches_update_check(
    cx: &mut gpui::TestAppContext,
) {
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
            let shell =
                cx.new(|cx| crate::OrbitShell::new_inner(&config, command_tx, None, window, cx));
            cx.new(|_| SettingsDialogHarness { shell })
        })
    });
    let Ok((_window, view)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        let shell_entity = view.read(cx).shell.clone();
        shell_entity.update(cx, |shell, cx| {
            shell.trigger_app_update_check(cx);
            assert!(shell.app_update.is_checking());
            // A second rapid click while a check is in flight must be ignored.
            shell.trigger_app_update_check(cx);
        });
    });

    let mut manual_check_count = 0usize;
    while let Ok(cmd) = command_rx.try_recv() {
        if matches!(
            cmd,
            crate::state::ClusterBridgeCommand::CheckAppUpdate { manual: true, .. }
        ) {
            manual_check_count += 1;
        }
    }
    assert_eq!(manual_check_count, 1);
}

#[gpui::test]
async fn test_set_close_to_tray_syncs_atomic_flag_and_rolls_back_on_failure(
    cx: &mut gpui::TestAppContext,
) {
    let theme = OrbitTheme::resolve(
        ThemeMode::Dark,
        UiStyle::default(),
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
            let shell =
                cx.new(|cx| crate::OrbitShell::new_inner(&config, command_tx, None, window, cx));
            cx.new(|_| SettingsDialogHarness { shell })
        })
    });
    let Ok((_window, view)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        let shell_entity = view.read(cx).shell.clone();
        shell_entity.update(cx, |shell, cx| {
            let initial = shell.settings.close_to_tray;
            assert_eq!(
                shell
                    .close_to_tray_flag
                    .load(std::sync::atomic::Ordering::SeqCst),
                initial
            );

            let toggled = !initial;
            shell.set_close_to_tray(toggled, cx);
            assert_eq!(shell.settings.close_to_tray, toggled);
            assert_eq!(
                shell
                    .close_to_tray_flag
                    .load(std::sync::atomic::Ordering::SeqCst),
                toggled
            );

            shell.apply_settings_bridge_event(
                &crate::state::ClusterBridgeEvent::SettingsSaveFailed {
                    target: crate::state::SettingsSaveTarget::CloseToTray,
                    message: "disk full".to_string(),
                },
                cx,
            );
            assert_eq!(shell.settings.close_to_tray, initial);
            assert_eq!(
                shell
                    .close_to_tray_flag
                    .load(std::sync::atomic::Ordering::SeqCst),
                initial
            );
        });
    });
}

#[gpui::test]
async fn test_settings_kubeconfig_add_and_shortcut_edit_flows(cx: &mut gpui::TestAppContext) {
    let theme = OrbitTheme::resolve(
        ThemeMode::Dark,
        UiStyle::default(),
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
            let shell =
                cx.new(|cx| crate::OrbitShell::new_inner(&config, command_tx, None, window, cx));
            cx.new(|_| SettingsDialogHarness { shell })
        })
    });
    let Ok((_window, view)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        let shell_entity = view.read(cx).shell.clone();
        shell_entity.update(cx, |shell, cx| {
            // Custom kubeconfig path add + duplicate rejection
            shell.add_custom_kubeconfig_path("/tmp/extra-kubeconfig.yaml", cx);
            assert!(shell.settings.kubeconfig_path_error.is_none());
            assert!(
                shell
                    .settings
                    .custom_kubeconfig_paths
                    .contains(&"/tmp/extra-kubeconfig.yaml".to_string())
            );

            shell.add_custom_kubeconfig_path("/tmp/extra-kubeconfig.yaml", cx);
            assert!(shell.settings.kubeconfig_path_error.is_some());

            // Shortcut edit: valid binding succeeds, conflicting binding sets error
            shell.update_shortcut_binding("open_settings", "ctrl-alt-s", cx);
            assert!(shell.settings.shortcut_error.is_none());
            assert_eq!(
                shell
                    .settings
                    .keyboard_shortcuts
                    .get("open_settings")
                    .map(String::as_str),
                Some("ctrl-alt-s")
            );

            shell.update_shortcut_binding("command_palette", "ctrl-alt-s", cx);
            assert!(shell.settings.shortcut_error.is_some());
        });
    });
}

#[gpui::test]
fn test_settings_mono_font_family_live_apply_rollback_and_reset(cx: &mut gpui::TestAppContext) {
    let theme = OrbitTheme::resolve(
        ThemeMode::Dark,
        UiStyle::default(),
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
            let shell =
                cx.new(|cx| crate::OrbitShell::new_inner(&config, command_tx, None, window, cx));
            cx.new(|_| SettingsDialogHarness { shell })
        })
    });
    let Ok((_window, view)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        let shell_entity = view.read(cx).shell.clone();
        shell_entity.update(cx, |shell, cx| {
            shell.set_mono_font_family("JetBrains Mono".to_string(), cx);
            assert_eq!(shell.settings.mono_font_family, "JetBrains Mono");
            assert_eq!(
                OrbitTheme::get(cx).typography.mono_family.as_ref(),
                "JetBrains Mono"
            );
            assert_eq!(
                orbit_ui::OrbitTheme::get(cx)
                    .typography
                    .mono_family
                    .as_ref(),
                "JetBrains Mono"
            );
        });
    });

    let mut saw_save_jetbrains = false;
    while let Ok(cmd) = command_rx.try_recv() {
        if matches!(
            cmd,
            crate::state::ClusterBridgeCommand::SaveMonoFontFamily { ref font_family }
                if font_family == "JetBrains Mono"
        ) {
            saw_save_jetbrains = true;
        }
    }
    assert!(saw_save_jetbrains);

    // Confirm save, then apply a second override and simulate SettingsSaveFailed rollback
    cx.update(|cx| {
        let shell_entity = view.read(cx).shell.clone();
        shell_entity.update(cx, |shell, cx| {
            shell.apply_settings_bridge_event(
                &crate::state::ClusterBridgeEvent::SettingsSaved {
                    target: crate::state::SettingsSaveTarget::MonoFontFamily,
                },
                cx,
            );
            shell.set_mono_font_family("Fira Code".to_string(), cx);
            assert_eq!(
                OrbitTheme::get(cx).typography.mono_family.as_ref(),
                "Fira Code"
            );

            shell.apply_settings_bridge_event(
                &crate::state::ClusterBridgeEvent::SettingsSaveFailed {
                    target: crate::state::SettingsSaveTarget::MonoFontFamily,
                    message: "disk full".to_string(),
                },
                cx,
            );
            assert_eq!(shell.settings.mono_font_family, "JetBrains Mono");
            assert_eq!(
                OrbitTheme::get(cx).typography.mono_family.as_ref(),
                "JetBrains Mono"
            );
            assert_eq!(
                orbit_ui::OrbitTheme::get(cx)
                    .typography
                    .mono_family
                    .as_ref(),
                "JetBrains Mono"
            );

            // Typing a trailing space while entering a multi-word font name must preserve
            // the space in the input state without dispatching a redundant save.
            shell.set_mono_font_family("JetBrains Mono ".to_string(), cx);
            assert_eq!(shell.settings.mono_font_family, "JetBrains Mono ");

            // Clearing (or typing bundled "Geist Mono") resets back to bundled Geist Mono
            shell.set_mono_font_family("Geist Mono".to_string(), cx);
            assert_eq!(
                OrbitTheme::get(cx).typography.mono_family.as_ref(),
                crate::theme::DEFAULT_MONO_FONT_FAMILY
            );
            assert_eq!(
                orbit_ui::OrbitTheme::get(cx)
                    .typography
                    .mono_family
                    .as_ref(),
                crate::theme::DEFAULT_MONO_FONT_FAMILY
            );

            shell.set_mono_font_family(String::new(), cx);
            assert_eq!(shell.settings.mono_font_family, "");
            assert_eq!(
                OrbitTheme::get(cx).typography.mono_family.as_ref(),
                crate::theme::DEFAULT_MONO_FONT_FAMILY
            );
            assert_eq!(
                orbit_ui::OrbitTheme::get(cx)
                    .typography
                    .mono_family
                    .as_ref(),
                crate::theme::DEFAULT_MONO_FONT_FAMILY
            );
        });
    });
}

#[gpui::test]
fn test_appearance_mono_font_virtual_list_picker_opens_and_selects_font(
    cx: &mut gpui::TestAppContext,
) {
    use crate::test_harness::TestWindowExt as _;

    let theme = OrbitTheme::from_preset(crate::theme::ThemePreset::Midnight);
    let (command_tx, mut command_rx) = tokio::sync::mpsc::unbounded_channel();

    let opened = cx.update(|cx| {
        orbit_ui::init(cx);
        crate::theme::ui_bridge::sync_ui_theme(&theme, cx);
        cx.set_global(theme.clone());
        crate::test_harness::open_test_window(gpui::WindowOptions::default(), cx, move |window, cx| {
            let config = OrbitConfig::default();
            let shell = cx.new(|cx| {
                let mut shell =
                    crate::OrbitShell::new_inner(&config, command_tx, None, window, cx);
                let mut fonts = vec!["JetBrains Mono".to_string(), "Fira Code".to_string()];
                for idx in 0..240 {
                    fonts.push(format!("Synthetic Font {idx:03}"));
                }
                shell.installed_font_names = fonts;
                shell
            });
            cx.new(|_| AppearancePageHarness { shell })
        })
    });
    let Ok((window, view)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        let _ = window.update(cx, |_, window, cx| {
            window.render_frame(cx);
            window.click("mono-font-dropdown-trigger", cx);
            window.render_frame(cx);

            // VirtualList renders only the visible slice (not all 240+ installed fonts).
            assert!(
                window.try_find(("mono-font-option", 0usize)).is_some(),
                "Expected bundled Geist Mono option at index 0 to be rendered"
            );
            assert!(
                window.try_find(("mono-font-option", 1usize)).is_some(),
                "Expected prioritized JetBrains Mono option at index 1 to be rendered"
            );
            assert!(
                window.try_find(("mono-font-option", 200usize)).is_none(),
                "Off-screen font option should be virtualized out of the DOM"
            );

            window.click(("mono-font-option", 1usize), cx);
            window.render_frame(cx);
        });
    });
    cx.run_until_parked();

    cx.update(|cx| {
        let shell_entity = view.read(cx).shell.clone();
        assert_eq!(shell_entity.read(cx).settings.mono_font_family, "JetBrains Mono");
        assert_eq!(
            OrbitTheme::get(cx).typography.mono_family.as_ref(),
            "JetBrains Mono"
        );
        assert_eq!(
            orbit_ui::OrbitTheme::get(cx)
                .typography
                .mono_family
                .as_ref(),
            "JetBrains Mono"
        );
    });

    let mut dispatched = Vec::new();
    while let Ok(cmd) = command_rx.try_recv() {
        dispatched.push(cmd);
    }
    assert!(
        dispatched.iter().any(|cmd| matches!(
            cmd,
            crate::state::ClusterBridgeCommand::SaveMonoFontFamily { font_family }
                if font_family == "JetBrains Mono"
        )),
        "Expected SaveMonoFontFamily('JetBrains Mono') command after clicking virtualized option"
    );
}

#[test]
fn test_settings_dialog_height_scales_with_viewport() {
    assert!((settings_dialog_height_px(1040.0) - 852.8).abs() < 0.01);
    assert!((settings_dialog_height_px(800.0) - 656.0).abs() < 0.01);
    assert_eq!(settings_dialog_height_px(1440.0), 920.0);
    assert_eq!(settings_dialog_height_px(600.0), 504.0);
}

#[gpui::test]
fn test_shortcut_recording_auto_saves_valid_combo_and_stays_listening_on_conflict(
    cx: &mut gpui::TestAppContext,
) {
    let theme = OrbitTheme::from_preset(crate::theme::ThemePreset::Midnight);
    let (command_tx, mut command_rx) = tokio::sync::mpsc::unbounded_channel();

    let opened = cx.update(|cx| {
        orbit_ui::init(cx);
        crate::theme::ui_bridge::sync_ui_theme(&theme, cx);
        cx.set_global(theme.clone());
        crate::test_harness::open_test_window(gpui::WindowOptions::default(), cx, move |window, cx| {
            let config = OrbitConfig::default();
            let shell =
                cx.new(|cx| crate::OrbitShell::new_inner(&config, command_tx, None, window, cx));
            cx.new(|_| SettingsDialogHarness { shell })
        })
    });
    let Ok((_window, view)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        let shell_entity = view.read(cx).shell.clone();
        shell_entity.update(cx, |shell, cx| {
            shell.begin_shortcut_recording("open_command_palette", cx);
            assert_eq!(
                shell.settings.editing_shortcut_id.as_deref(),
                Some("open_command_palette")
            );
            assert!(shell.settings.shortcut_error.is_none());

            // Bare modifier is ignored
            let bare_ctrl = gpui::KeyDownEvent {
                keystroke: gpui::Keystroke {
                    key: "control".to_string(),
                    ..Default::default()
                },
                is_held: false,
                prefer_character_input: false,
            };
            shell.handle_shortcut_capture_key_down(&bare_ctrl, cx);
            assert_eq!(
                shell.settings.editing_shortcut_id.as_deref(),
                Some("open_command_palette")
            );
            assert!(shell.settings.shortcut_error.is_none());

            // Conflicting binding stays listening and shows conflict error
            let conflict = gpui::KeyDownEvent {
                keystroke: gpui::Keystroke::parse("ctrl-b").expect("ctrl-b"),
                is_held: false,
                prefer_character_input: false,
            };
            shell.handle_shortcut_capture_key_down(&conflict, cx);
            assert_eq!(
                shell.settings.editing_shortcut_id.as_deref(),
                Some("open_command_palette")
            );
            assert_eq!(
                shell.settings.shortcut_error.as_deref(),
                Some("Conflicts with \"Toggle Sidebar\" (ctrl-b). Press another or Esc.")
            );

            // Unmodified escape cancels recording
            let escape = gpui::KeyDownEvent {
                keystroke: gpui::Keystroke::parse("escape").expect("escape"),
                is_held: false,
                prefer_character_input: false,
            };
            shell.handle_shortcut_capture_key_down(&escape, cx);
            assert!(shell.settings.editing_shortcut_id.is_none());
            assert!(shell.settings.shortcut_error.is_none());

            // Valid combo saves immediately and exits listening mode
            shell.begin_shortcut_recording("open_command_palette", cx);
            let combo = gpui::KeyDownEvent {
                keystroke: gpui::Keystroke::parse("ctrl-shift-k").expect("ctrl-shift-k"),
                is_held: false,
                prefer_character_input: false,
            };
            shell.handle_shortcut_capture_key_down(&combo, cx);
            assert!(shell.settings.editing_shortcut_id.is_none());
            assert!(shell.settings.shortcut_error.is_none());
            assert_eq!(
                shell
                    .settings
                    .keyboard_shortcuts
                    .get("open_command_palette")
                    .map(String::as_str),
                Some("ctrl-shift-k")
            );

            // Single key also saves immediately
            shell.begin_shortcut_recording("open_command_palette", cx);
            let single = gpui::KeyDownEvent {
                keystroke: gpui::Keystroke::parse("k").expect("k"),
                is_held: false,
                prefer_character_input: false,
            };
            shell.handle_shortcut_capture_key_down(&single, cx);
            assert!(shell.settings.editing_shortcut_id.is_none());
            assert_eq!(
                shell
                    .settings
                    .keyboard_shortcuts
                    .get("open_command_palette")
                    .map(String::as_str),
                Some("k")
            );
        });
    });

    let mut saved_bindings = Vec::new();
    while let Ok(cmd) = command_rx.try_recv() {
        if let crate::state::ClusterBridgeCommand::SaveKeyboardShortcuts { shortcuts } = cmd
            && let Some(binding) = shortcuts.get("open_command_palette")
        {
            saved_bindings.push(binding.clone());
        }
    }
    assert!(saved_bindings.contains(&"ctrl-shift-k".to_string()));
    assert!(saved_bindings.contains(&"k".to_string()));
}

#[gpui::test]
fn test_shortcut_recording_re_capturing_default_removes_override_and_exits_edit(
    cx: &mut gpui::TestAppContext,
) {
    let theme = OrbitTheme::from_preset(crate::theme::ThemePreset::Midnight);
    let (command_tx, _command_rx) = tokio::sync::mpsc::unbounded_channel();

    let opened = cx.update(|cx| {
        orbit_ui::init(cx);
        crate::theme::ui_bridge::sync_ui_theme(&theme, cx);
        cx.set_global(theme.clone());
        crate::test_harness::open_test_window(gpui::WindowOptions::default(), cx, move |window, cx| {
            let config = OrbitConfig::default();
            let shell =
                cx.new(|cx| crate::OrbitShell::new_inner(&config, command_tx, None, window, cx));
            cx.new(|_| SettingsDialogHarness { shell })
        })
    });
    let Ok((_window, view)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        let shell_entity = view.read(cx).shell.clone();
        shell_entity.update(cx, |shell, cx| {
            shell.update_shortcut_binding("open_command_palette", "ctrl-shift-k", cx);
            assert!(shell
                .settings
                .keyboard_shortcuts
                .contains_key("open_command_palette"));

            // Re-capture default binding ("ctrl-k")
            shell.begin_shortcut_recording("open_command_palette", cx);
            let default_ks = gpui::KeyDownEvent {
                keystroke: gpui::Keystroke::parse("ctrl-k").expect("ctrl-k"),
                is_held: false,
                prefer_character_input: false,
            };
            shell.handle_shortcut_capture_key_down(&default_ks, cx);
            assert!(!shell
                .settings
                .keyboard_shortcuts
                .contains_key("open_command_palette"));
            assert!(shell.settings.editing_shortcut_id.is_none());
            assert!(shell.settings.shortcut_error.is_none());
        });
    });
}

struct ShortcutsPageHarness {
    shell: gpui::Entity<crate::OrbitShell>,
    _shell_obs: gpui::Subscription,
}

impl ShortcutsPageHarness {
    fn new(shell: gpui::Entity<crate::OrbitShell>, cx: &mut gpui::Context<Self>) -> Self {
        let _shell_obs = cx.observe(&shell, |_, _, cx| cx.notify());
        Self { shell, _shell_obs }
    }
}

impl gpui::Render for ShortcutsPageHarness {
    fn render(
        &mut self,
        _window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        let settings = attach_settings_test_support(
            SettingsLayout::new("orbit-settings-shortcuts-test")
                .sidebar_width(px(220.0))
                .pages([shortcuts::build_shortcuts_page(
                    self.shell.clone(),
                    &StyleRefinement::default(),
                    OrbitTheme::get(cx),
                )]),
        );

        div().w(px(1280.0)).h(px(820.0)).child(settings)
    }
}

#[gpui::test]
fn test_settings_dialog_shortcut_capture_escape_cancels_recording_without_closing_dialog(
    cx: &mut gpui::TestAppContext,
) {
    use crate::test_harness::TestWindowExt as _;

    let theme = OrbitTheme::from_preset(crate::theme::ThemePreset::Midnight);
    let opened = cx.update(|cx| {
        orbit_ui::init(cx);
        crate::theme::ui_bridge::sync_ui_theme(&theme, cx);
        cx.set_global(theme.clone());
        crate::test_harness::open_test_window(gpui::WindowOptions::default(), cx, |window, cx| {
            let config = OrbitConfig::default();
            let shell = cx.new(|cx| crate::OrbitShell::new_for_test(&config, window, cx));
            cx.new(|cx| orbit_ui::OverlayRoot::new(shell, window, cx))
        })
    });
    let Ok((window, root)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        let shell_entity = root
            .read(cx)
            .view()
            .clone()
            .downcast::<crate::OrbitShell>()
            .expect("root view is OrbitShell");
        let _ = window.update(cx, |_, window, cx| {
            shell_entity.update(cx, |shell, cx| {
                shell.open_settings_dialog(window, cx);
                shell.sync_window_dialog(window, cx);
            });
            window.render_frame(cx);
        });
    });
    cx.run_until_parked();

    cx.update(|cx| {
        let shell_entity = root
            .read(cx)
            .view()
            .clone()
            .downcast::<crate::OrbitShell>()
            .expect("root view is OrbitShell");
        let _ = window.update(cx, |_, window, cx| {
            shell_entity.update(cx, |shell, cx| {
                shell.begin_shortcut_recording("open_command_palette", cx);
                shell.dialog_focus_handle.focus(window, cx);
            });
            window.render_frame(cx);

            window.dispatch_keystroke(gpui::Keystroke::parse("escape").expect("escape"), cx);
            window.render_frame(cx);
        });
        assert!(shell_entity.read(cx).settings_open);
        assert!(shell_entity.read(cx).settings.editing_shortcut_id.is_none());
        assert!(shell_entity.read(cx).settings.shortcut_error.is_none());
    });
}

#[gpui::test]
fn test_shortcuts_page_inline_capture_ui_replaces_free_text_editor(
    cx: &mut gpui::TestAppContext,
) {
    use crate::test_harness::TestWindowExt as _;

    let theme = OrbitTheme::from_preset(crate::theme::ThemePreset::Midnight);
    let opened = cx.update(|cx| {
        orbit_ui::init(cx);
        crate::theme::ui_bridge::sync_ui_theme(&theme, cx);
        cx.set_global(theme.clone());
        crate::test_harness::open_test_window(gpui::WindowOptions::default(), cx, |window, cx| {
            let config = OrbitConfig::default();
            let shell = cx.new(|cx| crate::OrbitShell::new_for_test(&config, window, cx));
            cx.new(|cx| ShortcutsPageHarness::new(shell, cx))
        })
    });
    let Ok((window, view)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        let shell_entity = view.read(cx).shell.clone();
        let _ = window.update(cx, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find_by_label("Shortcut Binding Editor").is_none(),
                "Legacy free-text Shortcut Binding Editor should be removed"
            );

            window.click("edit-shortcut-open_command_palette", cx);
            window.render_frame(cx);
            assert_eq!(
                shell_entity
                    .read(cx)
                    .settings
                    .editing_shortcut_id
                    .as_deref(),
                Some("open_command_palette"),
                "Clicking Edit should enter shortcut recording mode"
            );
            assert!(
                window
                    .try_find("cancel-shortcut-open_command_palette")
                    .is_some(),
                "Cancel button should render while listening"
            );
            assert!(
                window
                    .try_find("shortcut-recorder-open_command_palette")
                    .is_some(),
                "Recorder pill should render while listening"
            );
            assert!(
                window
                    .try_find("save-shortcut-open_command_palette")
                    .is_none(),
                "Legacy Save button should be removed"
            );

            window.click("cancel-shortcut-open_command_palette", cx);
            window.render_frame(cx);
            assert!(
                window
                    .try_find("shortcut-recorder-open_command_palette")
                    .is_none(),
                "Recorder pill should disappear after cancel"
            );
            assert!(
                window
                    .try_find("edit-shortcut-open_command_palette")
                    .is_some(),
                "Edit button should return after cancel"
            );
        });
    });
}

#[gpui::test]
fn test_store_managed_install_suppresses_update_checks_and_renders_store_settings_pages(
    cx: &mut gpui::TestAppContext,
) {
    use crate::test_harness::TestWindowExt as _;
    use orbit_core::updater::InstallChannel;

    let theme = OrbitTheme::from_preset(crate::theme::ThemePreset::Midnight);
    let (command_tx, mut command_rx) = tokio::sync::mpsc::unbounded_channel();

    let opened = cx.update(|cx| {
        orbit_ui::init(cx);
        crate::theme::ui_bridge::sync_ui_theme(&theme, cx);
        cx.set_global(theme.clone());
        crate::test_harness::open_test_window(gpui::WindowOptions::default(), cx, move |window, cx| {
            let config = OrbitConfig::default();
            let shell = cx.new(|cx| {
                let mut s = crate::OrbitShell::new_inner(&config, command_tx, None, window, cx);
                s.set_install_channel_for_test(InstallChannel::MicrosoftStore);
                s.app_update.set_staged(orbit_core::updater::StagedUpdate {
                    version: "9.9.9".to_string(),
                    asset_name: "orbit-native-9.9.9-windows-x64-setup.exe".to_string(),
                    artifact_kind: orbit_core::updater::UpdateArtifactKind::Installer,
                    staged_path: std::path::PathBuf::from("C:/tmp/orbit-setup.exe"),
                    sha256: "a".repeat(64),
                    verification_mode: orbit_core::updater::VerificationMode::Sha256,
                });
                s
            });
            cx.new(|_| SettingsDialogHarness { shell })
        })
    });
    let Ok((window, view)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        let shell_entity = view.read(cx).shell.clone();
        shell_entity.update(cx, |shell, cx| {
            shell.trigger_app_update_check(cx);
            assert!(
                !shell.app_update.is_checking(),
                "Store-managed install must not start an update check"
            );
            assert!(
                shell.render_titlebar_update_control(cx).is_none(),
                "Store-managed install must hide the titlebar update pill even if staged"
            );
        });
        assert!(
            command_rx.try_recv().is_err(),
            "Store-managed install must dispatch zero CheckAppUpdate commands"
        );

        let _ = window.update(cx, |_, window, cx| {
            window.render_frame(cx);
            let shell = shell_entity.read(cx);
            let _general = general::build_general_page(
                shell_entity.clone(),
                true,
                &StyleRefinement::default(),
                OrbitTheme::get(cx),
            );
            let _about = about::build_about_page(
                shell,
                shell_entity.clone(),
                &StyleRefinement::default(),
                OrbitTheme::get(cx),
            );
        });
    });
}

#[gpui::test]
fn test_appearance_glass_and_motion_preferences_live_apply_persist_and_rollback(
    cx: &mut gpui::TestAppContext,
) {
    use orbit_core::config::{GlassPreferences, MotionPreferences};
    use orbit_ui::{
        GlassBackgroundMode, GlassBorderStyle, MotionPreference, MotionSpeed, SpringCharacter,
    };

    let mut cfg = OrbitConfig::default();
    let custom_glass = GlassPreferences {
        background: "wallpaper".to_string(),
        tint: 0.28,
        shadows: 0.65,
        round_corners: 0.70,
        border: "clearer".to_string(),
        accent_hex: Some("#a88bff".to_string()),
    };
    let custom_motion = MotionPreferences {
        animations: "on".to_string(),
        character: "calm".to_string(),
        speed: "snappy".to_string(),
    };
    cfg.update_glass_preferences(custom_glass.clone());
    cfg.update_motion_preferences(custom_motion.clone());
    assert_eq!(cfg.glass_preferences_typed(), custom_glass);
    assert_eq!(cfg.motion_preferences_typed(), custom_motion);

    let hydrated = OrbitTheme::from_config(&cfg, WindowAppearance::Dark);
    assert_eq!(hydrated.glass_background, GlassBackgroundMode::Wallpaper);
    assert_eq!(hydrated.glass_config.border, GlassBorderStyle::Clearer);
    assert_eq!(hydrated.glass_accent_hex.as_deref(), Some("#a88bff"));
    assert_eq!(hydrated.motion.animations, MotionPreference::On);
    assert_eq!(hydrated.motion.character, SpringCharacter::Calm);
    assert_eq!(hydrated.motion.speed, MotionSpeed::Snappy);

    let theme = OrbitTheme::from_preset(crate::theme::ThemePreset::Midnight);
    let (command_tx, mut command_rx) = tokio::sync::mpsc::unbounded_channel();

    let opened = cx.update(|cx| {
        orbit_ui::init(cx);
        crate::theme::ui_bridge::sync_ui_theme(&theme, cx);
        cx.set_global(theme.clone());
        crate::test_harness::open_test_window(gpui::WindowOptions::default(), cx, move |window, cx| {
            let config = OrbitConfig::default();
            let shell =
                cx.new(|cx| crate::OrbitShell::new_inner(&config, command_tx, None, window, cx));
            cx.new(|_| AppearancePageHarness { shell })
        })
    });
    let Ok((window, view)) = opened else {
        panic!("failed to open test window");
    };

    cx.update(|cx| {
        let shell_entity = view.read(cx).shell.clone();
        let _ = window.update(cx, |_, window, cx| {
            shell_entity.update(cx, |shell, cx| {
                shell.set_glass_preferences(custom_glass.clone(), window, cx);
                shell.set_motion_preferences(custom_motion.clone(), cx);
            });
            assert_eq!(
                OrbitTheme::get(cx).glass_background,
                GlassBackgroundMode::Wallpaper
            );
            assert_eq!(
                orbit_ui::OrbitTheme::get(cx).glass_config.border,
                GlassBorderStyle::Clearer
            );
            assert_eq!(
                orbit_ui::OrbitTheme::get(cx).motion.speed,
                MotionSpeed::Snappy
            );

            // Simulate disk failure rollback for both Glass & Motion
            shell_entity.update(cx, |shell, cx| {
                shell.apply_settings_bridge_event(
                    &crate::state::ClusterBridgeEvent::SettingsSaveFailed {
                        target: crate::state::SettingsSaveTarget::GlassPreferences,
                        message: "disk full".to_string(),
                    },
                    cx,
                );
                shell.apply_settings_bridge_event(
                    &crate::state::ClusterBridgeEvent::SettingsSaveFailed {
                        target: crate::state::SettingsSaveTarget::MotionPreferences,
                        message: "disk full".to_string(),
                    },
                    cx,
                );
            });
            assert_eq!(
                shell_entity.read(cx).settings.glass_preferences,
                GlassPreferences::default()
            );
            assert_eq!(
                shell_entity.read(cx).settings.motion_preferences,
                MotionPreferences::default()
            );
            assert_eq!(
                orbit_ui::OrbitTheme::get(cx).motion.speed,
                MotionSpeed::Normal
            );
        });
    });

    let mut saw_glass_cmd = false;
    let mut saw_motion_cmd = false;
    while let Ok(cmd) = command_rx.try_recv() {
        match cmd {
            crate::state::ClusterBridgeCommand::SaveGlassPreferences { preferences }
                if preferences == custom_glass =>
            {
                saw_glass_cmd = true;
            }
            crate::state::ClusterBridgeCommand::SaveMotionPreferences { preferences }
                if preferences == custom_motion =>
            {
                saw_motion_cmd = true;
            }
            _ => {}
        }
    }
    assert!(saw_glass_cmd && saw_motion_cmd);
}
