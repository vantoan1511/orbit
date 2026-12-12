use gpui::assets::IconName;
use gpui::component::{
    Sizable as _,
    button::{Button, ButtonVariants as _},
    setting::{SettingField, SettingGroup, SettingItem, SettingPage},
};
use gpui::{Entity, StyleRefinement, div, prelude::*};
use orbit_core::config::OrbitConfig;

use crate::OrbitShell;
use crate::theme::OrbitTheme;

pub(super) fn build_about_page(
    shell: &OrbitShell,
    shell_entity: Entity<OrbitShell>,
    page_header_style: &StyleRefinement,
) -> SettingPage {
    let sidebar_status = if shell.sidebar.is_collapsed {
        "Collapsed".to_string()
    } else {
        format!("Expanded ({:.0}px)", shell.sidebar.panel_width)
    };
    let config_path = OrbitConfig::file_path()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "~/.orbit/config.json".to_string());
    let version = format!("v{}", env!("CARGO_PKG_VERSION"));
    let arch = format!("{} / {}", std::env::consts::OS, std::env::consts::ARCH);

    let shell_update = shell_entity;

    SettingPage::new("About & Updates")
        .icon(IconName::Info)
        .resettable(false)
        .header_style(page_header_style)
        .group(
            SettingGroup::new()
                .title("Application")
                .item(
                    SettingItem::new(
                        "Version",
                        SettingField::render(move |_, _, cx| {
                            super::render_mono_value(OrbitTheme::get(cx), version.clone())
                        }),
                    )
                    .description("Installed Orbit native desktop version."),
                )
                .item(
                    SettingItem::new(
                        "Platform",
                        SettingField::render(move |_, _, cx| {
                            super::render_mono_value(OrbitTheme::get(cx), arch.clone())
                        }),
                    )
                    .description("Operating system and CPU architecture."),
                )
                .item(
                    SettingItem::new(
                        "Updates",
                        SettingField::render(move |_, _, cx| {
                            let theme = OrbitTheme::get(cx);
                            let update_state = shell_update.read(cx).app_update.clone();
                            let shell_check = shell_update.clone();

                            let status_label = if update_state.is_applying() {
                                "Applying update...".to_string()
                            } else if let Some(ver) = update_state.staged_version() {
                                format!("Ready: v{ver}")
                            } else {
                                "Up to date".to_string()
                            };

                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(super::render_mono_value(theme, status_label))
                                .child(
                                    Button::new("settings-check-updates-btn")
                                        .label("Check for Updates")
                                        .ghost()
                                        .xsmall()
                                        .on_click(move |_, _, cx| {
                                            shell_check.update(cx, |shell, cx| {
                                                shell.trigger_app_update_check(cx);
                                            });
                                        }),
                                )
                        }),
                    )
                    .description("Check GitHub Releases for a newer Orbit version."),
                ),
        )
        .group(
            SettingGroup::new()
                .title("Shell & Storage")
                .item(
                    SettingItem::new(
                        "Config File",
                        SettingField::render(move |_, _, cx| {
                            super::render_mono_value(OrbitTheme::get(cx), config_path.clone())
                        }),
                    )
                    .description(
                        "Shared configuration file location for appearance and shell preferences.",
                    ),
                )
                .item(
                    SettingItem::new(
                        "Sidebar Layout",
                        SettingField::render(move |_, _, cx| {
                            super::render_mono_value(OrbitTheme::get(cx), sidebar_status.clone())
                        }),
                    )
                    .description("Current workspace sidebar collapse state and width."),
                ),
        )
}
