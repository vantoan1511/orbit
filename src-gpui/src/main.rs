// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod add_cluster_state;
mod app;
mod bridge;
pub mod components;
pub mod icons;
pub mod navigation;
mod shell;
mod state;
pub mod theme;
pub mod views;
mod watch_state;

pub(crate) use crate::components::{
    PortForwardModalState, ResourceDrawerState, WorkloadActionModalState,
};
pub use app::*;

use gpui::{App, WindowAppearance, prelude::*};

use crate::theme::OrbitTheme;

fn main() -> std::process::ExitCode {
    if let Ok(current_exe) = std::env::current_exe() {
        orbit_core::updater::cleanup_stale_update_artifacts(&current_exe);
    }
    let mut startup_timer = StartupTimer::start();
    let config = load_startup_config();
    startup_timer.mark(StartupPhase::LoadStartupConfig);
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

            cx.bind_keys([
                gpui::KeyBinding::new("ctrl-k", OpenCommandPalette, Some("!OrbitTerminal")),
                gpui::KeyBinding::new("cmd-k", OpenCommandPalette, Some("!OrbitTerminal")),
                gpui::KeyBinding::new("ctrl-p", OpenCommandPalette, Some("!OrbitTerminal")),
                gpui::KeyBinding::new("cmd-p", OpenCommandPalette, Some("!OrbitTerminal")),
                gpui::KeyBinding::new("ctrl-b", ToggleSidebar, Some("!OrbitTerminal")),
                gpui::KeyBinding::new("cmd-b", ToggleSidebar, Some("!OrbitTerminal")),
                gpui::KeyBinding::new("ctrl-,", OpenSettings, Some("!OrbitTerminal")),
                gpui::KeyBinding::new("cmd-,", OpenSettings, Some("!OrbitTerminal")),
                gpui::KeyBinding::new("ctrl-`", ToggleTerminal, None),
                gpui::KeyBinding::new("cmd-`", ToggleTerminal, None),
                gpui::KeyBinding::new("ctrl-\\", SplitPaneRight, Some("!OrbitTerminal")),
                gpui::KeyBinding::new("cmd-\\", SplitPaneRight, Some("!OrbitTerminal")),
                gpui::KeyBinding::new("ctrl-shift-\\", SplitPaneDown, Some("!OrbitTerminal")),
                gpui::KeyBinding::new("cmd-shift-\\", SplitPaneDown, Some("!OrbitTerminal")),
            ]);

            cx.on_window_closed(|cx, _window_id| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            let initial_theme = OrbitTheme::from_config(&config, WindowAppearance::Dark);
            let bounds = OrbitShell::default_window_bounds(cx);
            let options = OrbitShell::window_options_for_theme(bounds, &initial_theme);
            let config_for_window = config.clone();

            if let Err(err) = gpui::open_window(options, cx, move |window, cx| {
                startup_timer.mark(StartupPhase::OpenWindow);
                let resolved_theme =
                    OrbitTheme::from_config(&config_for_window, window.appearance());
                apply_theme(resolved_theme, window, cx);
                cx.new(|cx| {
                    let mut shell = OrbitShell::new_with_startup_timer(
                        &config_for_window,
                        Some(startup_timer),
                        window,
                        cx,
                    );
                    if let Some(timer) = shell.startup_timer.as_mut() {
                        timer.mark(StartupPhase::OrbitShellNew);
                    }
                    shell
                })
            }) {
                eprintln!("Failed to open Orbit GPUI window: {err}");
                open_failed_for_run.store(true, std::sync::atomic::Ordering::SeqCst);
                cx.quit();
            }
        });

    gpui_exit_code_for_window_open(open_failed.load(std::sync::atomic::Ordering::SeqCst))
}

#[cfg(test)]
#[path = "tests/main.rs"]
mod tests;
