// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod add_cluster_state;
mod app;
mod bridge;
pub mod components;
pub mod icons;
pub mod navigation;
mod shell;
pub mod single_instance;
mod state;
pub mod theme;
pub mod tray;
pub mod views;
mod watch_state;

pub(crate) use crate::components::{
    PortForwardModalState, ResourceDrawerState, WorkloadActionModalState,
};
pub use app::*;

use gpui::{App, WindowAppearance, prelude::*};

use crate::theme::OrbitTheme;

fn main() -> std::process::ExitCode {
    let hidden_launch = crate::tray::is_hidden_launch(std::env::args());
    let single_instance_rx = match crate::single_instance::acquire_default(
        crate::single_instance::should_signal_existing_instance(hidden_launch),
    ) {
        Ok(crate::single_instance::SingleInstanceOutcome::Primary {
            guard,
            activation_rx,
        }) => {
            crate::single_instance::install_active_guard(guard);
            Some(activation_rx)
        }
        Ok(crate::single_instance::SingleInstanceOutcome::Secondary { .. }) => {
            return std::process::ExitCode::SUCCESS;
        }
        Ok(crate::single_instance::SingleInstanceOutcome::Bypassed) => None,
        Err(err) => {
            eprintln!("Warning: Single-instance guard unavailable: {err}");
            None
        }
    };

    if let Ok(current_exe) = std::env::current_exe() {
        orbit_core::updater::cleanup_stale_update_artifacts(&current_exe);
    }
    let mut startup_timer = StartupTimer::start();
    let StartupConfigBundle {
        config,
        migration_marker,
    } = load_startup_config();
    startup_timer.mark(StartupPhase::LoadStartupConfig);

    if let Err(err) = orbit_core::logger::init_logger(config.max_log_files()) {
        eprintln!("Failed to initialize Orbit file logger: {err}");
    }
    let initial_autostart_status = orbit_core::autostart::reconcile_on_startup(&config);

    let open_failed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let open_failed_for_run = std::sync::Arc::clone(&open_failed);

    gpui::application()
        .with_assets(gpui::assets::AllAssets)
        .run(move |cx: &mut App| {
            gpui::init(cx);
            startup_timer.mark(StartupPhase::GpuiInit);

            if let Err(err) = crate::icons::register_lucide_font(cx) {
                tracing::warn!(error = %err, "Failed to register embedded Lucide icon font");
            }
            startup_timer.mark(StartupPhase::RegisterLucideFont);

            if let Err(err) = crate::theme::register_bundled_fonts(cx) {
                tracing::warn!(error = %err, "Failed to register bundled Inter and Geist Mono fonts");
            }
            startup_timer.mark(StartupPhase::RegisterBundledFonts);

            crate::state::apply_orbit_keybindings(&config.keyboard_shortcuts(), cx);

            let (tray_handle, tray_rx) = match crate::tray::OrbitTrayHandle::init() {
                Ok((handle, rx)) => (Some(handle), Some(rx)),
                Err(err) => {
                    tracing::warn!("System tray unavailable: {err}");
                    (None, None)
                }
            };
            let tray_available = tray_handle
                .as_ref()
                .is_some_and(crate::tray::OrbitTrayHandle::is_registered);
            if tray_handle.is_some() && !tray_available {
                tracing::warn!(
                    "System tray icon was not registered by OS shell; showing main window and disabling close-to-tray"
                );
            }
            let close_to_tray_flag =
                std::sync::Arc::new(std::sync::atomic::AtomicBool::new(config.close_to_tray()));
            let force_quit_flag =
                std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));

            cx.on_window_closed(|cx, _window_id| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            let initial_theme = OrbitTheme::from_config(&config, WindowAppearance::Dark);
            let bounds = OrbitShell::default_window_bounds(cx);
            let mut options = OrbitShell::window_options_for_theme(bounds, &initial_theme);
            let show_initially =
                crate::tray::should_show_window_initially(hidden_launch, tray_available);
            options.show = show_initially;
            options.focus = show_initially;

            let config_for_window = config.clone();
            let migration_marker_for_window = migration_marker.clone();
            let close_flag_for_window = std::sync::Arc::clone(&close_to_tray_flag);
            let force_quit_for_window = std::sync::Arc::clone(&force_quit_flag);
            let autostart_for_window = initial_autostart_status.clone();

            match gpui::open_window(options, cx, move |window, cx| {
                startup_timer.mark(StartupPhase::OpenWindow);
                let resolved_theme =
                    OrbitTheme::from_config(&config_for_window, window.appearance());
                apply_theme(resolved_theme, window, cx);

                let close_flag_cb = std::sync::Arc::clone(&close_flag_for_window);
                let force_quit_cb = std::sync::Arc::clone(&force_quit_for_window);
                window.on_window_should_close(cx, move |window, cx| {
                    crate::tray::handle_window_close_request(
                        &close_flag_cb,
                        &force_quit_cb,
                        tray_available,
                        window,
                        cx,
                    ) == crate::tray::WindowCloseAction::ExitApplication
                });

                cx.new(|cx| {
                    let mut shell = OrbitShell::new_with_startup_timer(
                        &config_for_window,
                        Some(startup_timer),
                        window,
                        cx,
                    );
                    shell.configure_tray_lifecycle(
                        close_flag_for_window,
                        force_quit_for_window,
                        tray_available,
                        autostart_for_window,
                    );
                    shell.configure_migration_welcome(
                        migration_marker_for_window,
                        &config_for_window,
                    );
                    shell.configure_whats_new(env!("CARGO_PKG_VERSION"), &config_for_window);
                    if let Some(timer) = shell.startup_timer.as_mut() {
                        timer.mark(StartupPhase::OrbitShellNew);
                    }
                    shell
                })
            }) {
                Ok((window_handle, _shell_entity)) => {
                    if let Some(mut activation_rx) = single_instance_rx {
                        cx.spawn(async move |cx| {
                            while activation_rx.recv().await.is_some() {
                                let _ = window_handle.update(cx, |_, window, cx| {
                                    crate::tray::restore_window_from_tray(window, cx);
                                });
                            }
                        })
                        .detach();
                    }
                    if let Some(mut rx) = tray_rx {
                        let force_quit_for_tray = std::sync::Arc::clone(&force_quit_flag);
                        cx.spawn(async move |cx| {
                            // Keep the native tray handle alive for the lifetime of the app.
                            let _keep_tray_alive = tray_handle;
                            while let Some(cmd) = rx.recv().await {
                                match cmd {
                                    crate::tray::TrayCommand::ShowMainWindow => {
                                        let _ = window_handle.update(cx, |_, window, cx| {
                                            crate::tray::restore_window_from_tray(window, cx);
                                        });
                                    }
                                    crate::tray::TrayCommand::QuitApplication => {
                                        force_quit_for_tray
                                            .store(true, std::sync::atomic::Ordering::SeqCst);
                                        let _ = window_handle.update(cx, |_, window, _| {
                                            window.remove_window();
                                        });
                                        cx.update(|cx| cx.quit());
                                        break;
                                    }
                                }
                            }
                        })
                        .detach();
                    }
                }
                Err(err) => {
                    eprintln!("Failed to open Orbit GPUI window: {err}");
                    open_failed_for_run.store(true, std::sync::atomic::Ordering::SeqCst);
                    cx.quit();
                }
            }
        });

    crate::single_instance::release_active_guard();
    gpui_exit_code_for_window_open(open_failed.load(std::sync::atomic::Ordering::SeqCst))
}

#[cfg(test)]
#[path = "tests/main.rs"]
mod tests;
