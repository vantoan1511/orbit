use gpui::{Entity, StyleRefinement, div, prelude::*, px};
use lucide_icons::Icon as LucideIcon;
use orbit_core::config::OrbitConfig;
use orbit_ui::{
    Button, ButtonSize, ButtonVariant, SettingsField, SettingsGroup, SettingsItem, SettingsPage,
};

use crate::OrbitShell;
use crate::icons::render_icon;
use crate::state::AppUpdateCheckStatus;
use crate::theme::OrbitTheme;

pub(super) fn build_about_page(
    shell: &OrbitShell,
    shell_entity: Entity<OrbitShell>,
    page_header_style: &StyleRefinement,
    theme: &OrbitTheme,
) -> SettingsPage {
    let sidebar_status = if shell.sidebar.is_collapsed {
        "Collapsed".to_string()
    } else {
        format!("Expanded ({:.0}px)", shell.sidebar.panel_width)
    };
    let config_path = OrbitConfig::file_path()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "~/.orbit/config.json".to_string());
    let logs_dir = OrbitConfig::logs_dir()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "~/.orbit/logs".to_string());
    let version = format!("v{}", env!("CARGO_PKG_VERSION"));
    let arch = format!("{} / {}", std::env::consts::OS, std::env::consts::ARCH);
    let is_dev_mode = OrbitConfig::is_dev_mode();

    let is_store_managed = shell.install_channel.is_store_managed();
    let shell_whats_new = shell_entity.clone();
    let shell_update = shell_entity.clone();
    let shell_diag = shell_entity;

    let mut page = SettingsPage::new("About & Updates")
        .icon(render_icon(LucideIcon::Info, px(15.0), theme.text.secondary))
        .resettable(false)
        .header_style(page_header_style)
        .group(
            SettingsGroup::new()
                .title("Application")
                .item(
                    SettingsItem::new(
                        "Version",
                        SettingsField::render(move |_, _, cx| {
                            let shell_open = shell_whats_new.clone();
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(super::render_mono_value(
                                    OrbitTheme::get(cx),
                                    version.clone(),
                                ))
                                .child(
                                    Button::new("settings-whats-new-btn", "What's New")
                                        .variant(ButtonVariant::Ghost)
                                        .size(ButtonSize::Xs)
                                        .on_click(move |_, window, cx| {
                                            shell_open.update(cx, |shell, cx| {
                                                shell.close_settings_dialog(window, cx);
                                                shell.open_whats_new_tab(cx);
                                            });
                                        }),
                                )
                        }),
                    )
                    .description("Installed Orbit native desktop version."),
                )
                .item(
                    SettingsItem::new(
                        "Platform",
                        SettingsField::render(move |_, _, cx| {
                            super::render_mono_value(OrbitTheme::get(cx), arch.clone())
                        }),
                    )
                    .description("Operating system and CPU architecture."),
                )
                .item(
                    SettingsItem::new(
                        "Updates",
                        SettingsField::render(move |_, _, cx| {
                            let theme = OrbitTheme::get(cx);
                            if is_store_managed {
                                let shell_store = shell_update.clone();
                                return div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(super::render_mono_value(
                                        theme,
                                        "Managed by Microsoft Store".to_string(),
                                    ))
                                    .child(
                                        Button::new(
                                            "settings-open-ms-store-btn",
                                            "Open Microsoft Store",
                                        )
                                        .variant(ButtonVariant::Ghost)
                                        .size(ButtonSize::Xs)
                                        .on_click(move |_, _, cx| {
                                            shell_store.update(cx, |shell, cx| {
                                                shell.open_microsoft_store(cx);
                                            });
                                        }),
                                    );
                            }

                            let update_state = shell_update.read(cx).app_update.clone();
                            let shell_check = shell_update.clone();

                            let status_label = if update_state.is_applying() {
                                "Applying update...".to_string()
                            } else {
                                match update_state.check_status() {
                                    AppUpdateCheckStatus::Checking => "Checking...".to_string(),
                                    AppUpdateCheckStatus::Downloading(ver) => {
                                        format!("Downloading v{ver}...")
                                    }
                                    AppUpdateCheckStatus::Failed(_)
                                        if update_state.staged_version().is_none() =>
                                    {
                                        "Check failed".to_string()
                                    }
                                    _ => match update_state.staged_version() {
                                        Some(ver) => format!("Ready: v{ver}"),
                                        None => "Up to date".to_string(),
                                    },
                                }
                            };
                            let is_checking = update_state.is_checking();
                            let is_busy = is_checking || update_state.is_applying();

                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(super::render_mono_value(theme, status_label))
                                .child(
                                    Button::new(
                                        "settings-check-updates-btn",
                                        if is_checking {
                                            "Checking..."
                                        } else {
                                            "Check for Updates"
                                        },
                                    )
                                    .variant(ButtonVariant::Ghost)
                                    .size(ButtonSize::Xs)
                                    .loading(is_checking)
                                    .disabled(is_busy)
                                    .on_click(move |_, _, cx| {
                                        shell_check.update(cx, |shell, cx| {
                                            shell.trigger_app_update_check(cx);
                                        });
                                    }),
                                )
                        }),
                    )
                    .description(if is_store_managed {
                        "Updates are installed automatically via Microsoft Store."
                    } else {
                        "Check GitHub Releases for a newer Orbit version."
                    }),
                ),
        )
        .group(
            SettingsGroup::new()
                .title("Shell & Storage")
                .item(
                    SettingsItem::new(
                        "Config File",
                        SettingsField::render(move |_, _, cx| {
                            super::render_mono_value(OrbitTheme::get(cx), config_path.clone())
                        }),
                    )
                    .description(
                        "Shared configuration file location for appearance and shell preferences.",
                    ),
                )
                .item(
                    SettingsItem::new(
                        "Logs Directory",
                        SettingsField::render(move |_, _, cx| {
                            super::render_mono_value(OrbitTheme::get(cx), logs_dir.clone())
                        }),
                    )
                    .description("Directory where rotating Orbit application logs are stored."),
                )
                .item(
                    SettingsItem::new(
                        "Sidebar Layout",
                        SettingsField::render(move |_, _, cx| {
                            super::render_mono_value(OrbitTheme::get(cx), sidebar_status.clone())
                        }),
                    )
                    .description("Current workspace sidebar collapse state and width."),
                ),
        );

    if is_dev_mode {
        let shell_diag_auto = shell_diag.clone();
        let shell_diag_tray = shell_diag.clone();
        let shell_diag_logs = shell_diag;

        page = page.group(
            SettingsGroup::new()
                .title("Dev Mode Diagnostics")
                .item(
                    SettingsItem::new(
                        "Runtime Mode",
                        SettingsField::render(move |_, _, cx| {
                            super::render_mono_value(
                                OrbitTheme::get(cx),
                                format!("Dev ({})", OrbitConfig::config_dir_name()),
                            )
                        }),
                    )
                    .description(
                        "Isolated development profile active via debug build or ORBIT_DEV=1.",
                    ),
                )
                .item(
                    SettingsItem::new(
                        "Autostart Backend & State",
                        SettingsField::render(move |_, _, cx| {
                            let label = shell_diag_auto
                                .read(cx)
                                .settings
                                .autostart_status
                                .as_ref()
                                .map(|s| {
                                    let state = if s.registered {
                                        "Registered"
                                    } else {
                                        "Not Registered"
                                    };
                                    format!(
                                        "{} — {} ({})",
                                        s.backend_kind.display_label(),
                                        state,
                                        s.app_name
                                    )
                                })
                                .unwrap_or_else(|| "Uninitialized".to_string());
                            super::render_mono_value(OrbitTheme::get(cx), label)
                        }),
                    )
                    .description(
                        "Set ORBIT_ALLOW_DEV_AUTOSTART=1 to target the real OS startup backend in dev mode.",
                    ),
                )
                .item(
                    SettingsItem::new(
                        "System Tray Status",
                        SettingsField::render(move |_, _, cx| {
                            let status = if shell_diag_tray.read(cx).tray_available {
                                format!("Active ({})", crate::tray::tray_tooltip_label())
                            } else {
                                "Unavailable".to_string()
                            };
                            super::render_mono_value(OrbitTheme::get(cx), status)
                        }),
                    )
                    .description("Native system tray availability for Close to System Tray."),
                )
                .item(
                    SettingsItem::new(
                        "Log Retention",
                        SettingsField::render(move |_, _, cx| {
                            let max_files = shell_diag_logs.read(cx).settings.max_log_files;
                            let count = OrbitConfig::logs_dir()
                                .map(|d| orbit_core::logger::inspect_log_retention(&d).total_files)
                                .unwrap_or(0);
                            super::render_mono_value(
                                OrbitTheme::get(cx),
                                format!("{count} / {max_files} files in orbit.log"),
                            )
                        }),
                    )
                    .description(
                        "Active + rotated archive files currently present in the dev logs directory.",
                    ),
                ),
        );
    }

    page
}
