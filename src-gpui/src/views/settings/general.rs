use gpui::{Axis, Entity, SharedString, StyleRefinement, div, prelude::*, px};
use lucide_icons::Icon as LucideIcon;
use orbit_core::config::{MAX_MAX_LOG_FILES, MIN_MAX_LOG_FILES, default_max_log_files};
use orbit_ui::{
    Button, ButtonSize, ButtonVariant, NumberFieldOptions, SettingsField, SettingsGroup,
    SettingsItem, SettingsPage,
};

use crate::OrbitShell;
use crate::icons::render_icon;
use crate::theme::{OrbitTheme, apply_text_step};

pub(super) fn build_general_page(
    shell_entity: Entity<OrbitShell>,
    is_store_managed: bool,
    page_header_style: &StyleRefinement,
    theme: &OrbitTheme,
) -> SettingsPage {
    let shell_log_get = shell_entity.clone();
    let shell_log_set = shell_entity.clone();

    let shell_term_get = shell_entity.clone();
    let shell_term_set = shell_entity.clone();

    let shell_kube_draft_get = shell_entity.clone();
    let shell_kube_draft_set = shell_entity.clone();
    let shell_kube = shell_entity.clone();

    let shell_updates_get = shell_entity.clone();
    let shell_updates_set = shell_entity.clone();

    let shell_startup_get = shell_entity.clone();
    let shell_startup_set = shell_entity.clone();

    let shell_tray_get = shell_entity.clone();
    let shell_tray_set = shell_entity;

    SettingsPage::new("General")
        .icon(render_icon(
            LucideIcon::Settings,
            px(15.0),
            theme.text.secondary,
        ))
        .default_open(true)
        .resettable(true)
        .header_style(page_header_style)
        .group(
            SettingsGroup::new().title("Logging").item(
                SettingsItem::new(
                    "Log Retention Limit",
                    SettingsField::number_input(
                        NumberFieldOptions {
                            min: MIN_MAX_LOG_FILES as f64,
                            max: MAX_MAX_LOG_FILES as f64,
                            step: 1.0,
                        },
                        move |cx| shell_log_get.read(cx).settings.max_log_files as f64,
                        move |val, cx| {
                            let clamped = val.round().max(MIN_MAX_LOG_FILES as f64) as usize;
                            shell_log_set.update(cx, |shell, cx| {
                                shell.set_max_log_files(clamped, cx);
                            });
                        },
                    )
                    .default_value(default_max_log_files() as f64),
                )
                .description(
                    "Maximum number of application log files to retain before rotation (1–1000).",
                ),
            ),
        )
        .group(
            SettingsGroup::new().title("Terminal").item(
                SettingsItem::new(
                    "Default Terminal Shell",
                    SettingsField::input(
                        move |cx| {
                            SharedString::from(
                                shell_term_get
                                    .read(cx)
                                    .settings
                                    .default_terminal_shell
                                    .clone(),
                            )
                        },
                        move |val: SharedString, cx| {
                            shell_term_set.update(cx, |shell, cx| {
                                shell.set_default_terminal_shell(val.to_string(), cx);
                            });
                        },
                    )
                    .default_value(SharedString::from("")),
                )
                .layout(Axis::Vertical)
                .description(
                    "Path to the default shell executable for local terminal sessions (leave empty for system default).",
                ),
            ),
        )
        .group(
            SettingsGroup::new()
                .title("Kubernetes")
                .item(
                    SettingsItem::new(
                        "Add Kubeconfig Path",
                        SettingsField::input(
                            move |cx| {
                                SharedString::from(
                                    shell_kube_draft_get
                                        .read(cx)
                                        .settings
                                        .kubeconfig_path_draft
                                        .clone(),
                                )
                            },
                            move |val: SharedString, cx| {
                                shell_kube_draft_set.update(cx, |shell, cx| {
                                    shell.settings.kubeconfig_path_draft = val.to_string();
                                    shell.settings.kubeconfig_path_error = None;
                                    cx.notify();
                                });
                            },
                        )
                        .default_value(SharedString::from("")),
                    )
                    .layout(Axis::Vertical)
                    .description("Enter a kubeconfig file path, then click Add Path below."),
                )
                .item(
                    SettingsItem::new(
                        "Custom Kubeconfig Paths",
                        SettingsField::render(move |_, _, cx| {
                            let theme = OrbitTheme::get(cx);
                            let paths =
                                shell_kube.read(cx).settings.custom_kubeconfig_paths.clone();
                            let draft = shell_kube.read(cx).settings.kubeconfig_path_draft.clone();
                            let error = shell_kube.read(cx).settings.kubeconfig_path_error.clone();
                            let shell_for_add = shell_kube.clone();
                            let shell_for_clear = shell_kube.clone();

                            div()
                                .flex()
                                .flex_col()
                                .gap_1p5()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            Button::new("add-kubeconfig-path-btn", "Add Path")
                                                .variant(ButtonVariant::Ghost)
                                                .size(ButtonSize::Xs)
                                                .on_click(move |_, _, cx| {
                                                    let candidate = draft.clone();
                                                    shell_for_add.update(cx, |shell, cx| {
                                                        shell.add_custom_kubeconfig_path(
                                                            &candidate, cx,
                                                        );
                                                        if shell
                                                            .settings
                                                            .kubeconfig_path_error
                                                            .is_none()
                                                        {
                                                            shell
                                                                .settings
                                                                .kubeconfig_path_draft
                                                                .clear();
                                                        }
                                                    });
                                                }),
                                        )
                                        .when(!paths.is_empty(), |el| {
                                            el.child(
                                                Button::new(
                                                    "clear-kubeconfig-paths-btn",
                                                    "Clear All",
                                                )
                                                .variant(ButtonVariant::Ghost)
                                                .size(ButtonSize::Xs)
                                                .on_click(move |_, _, cx| {
                                                    shell_for_clear.update(cx, |shell, cx| {
                                                        shell.set_custom_kubeconfig_paths(
                                                            Vec::new(),
                                                            cx,
                                                        );
                                                    });
                                                }),
                                            )
                                        }),
                                )
                                .when(paths.is_empty(), |el| {
                                    el.child(
                                        apply_text_step(div(), theme.typography.size_xs)
                                            .text_color(theme.text.muted)
                                            .child("No custom kubeconfig paths configured."),
                                    )
                                })
                                .children(paths.iter().enumerate().map(|(idx, path)| {
                                    let path_for_remove = path.clone();
                                    let shell_for_remove = shell_kube.clone();
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .child(super::render_mono_value(theme, path.clone()))
                                        .child(
                                            Button::new(("remove-kubeconfig-path", idx), "Remove")
                                                .variant(ButtonVariant::Ghost)
                                                .size(ButtonSize::Xs)
                                                .on_click(move |_, _, cx| {
                                                    let target = path_for_remove.clone();
                                                    shell_for_remove.update(cx, |shell, cx| {
                                                        shell.remove_custom_kubeconfig_path(
                                                            &target, cx,
                                                        );
                                                    });
                                                }),
                                        )
                                }))
                                .when_some(error, |el, msg| {
                                    el.child(
                                        apply_text_step(div(), theme.typography.size_xs)
                                            .text_color(theme.semantic.danger.solid)
                                            .child(msg),
                                    )
                                })
                        }),
                    )
                    .layout(Axis::Vertical)
                    .description(
                        "Additional kubeconfig file paths used to discover Kubernetes cluster contexts.",
                    ),
                ),
        )
        .group(
            SettingsGroup::new()
                .title("Updates & Startup")
                .item(if is_store_managed {
                    SettingsItem::new(
                        "Automatically Check for Updates",
                        SettingsField::render(move |_, _, cx| {
                            super::render_mono_value(
                                OrbitTheme::get(cx),
                                "Managed by Store".to_string(),
                            )
                        }),
                    )
                    .description("Automatic updates are managed by the Microsoft Store.")
                } else {
                    SettingsItem::new(
                        "Automatically Check for Updates",
                        SettingsField::switch(
                            move |cx| shell_updates_get.read(cx).settings.auto_check_updates,
                            move |enabled, cx| {
                                shell_updates_set.update(cx, |shell, cx| {
                                    shell.set_auto_check_updates(enabled, cx);
                                });
                            },
                        )
                        .default_value(true),
                    )
                    .description("Periodically check for new Orbit releases in the background.")
                })
                .item(
                    SettingsItem::new(
                        "Launch on Startup",
                        SettingsField::switch(
                            move |cx| shell_startup_get.read(cx).settings.launch_on_startup,
                            move |enabled, cx| {
                                shell_startup_set.update(cx, |shell, cx| {
                                    shell.set_launch_on_startup(enabled, cx);
                                });
                            },
                        )
                        .default_value(false),
                    )
                    .description("Automatically launch Orbit when signing into your desktop."),
                )
                .item(
                    SettingsItem::new(
                        "Close to System Tray",
                        SettingsField::switch(
                            move |cx| shell_tray_get.read(cx).settings.close_to_tray,
                            move |enabled, cx| {
                                shell_tray_set.update(cx, |shell, cx| {
                                    shell.set_close_to_tray(enabled, cx);
                                });
                            },
                        )
                        .default_value(true),
                    )
                    .description("Keep Orbit running in the system tray when closing the window."),
                ),
        )
}
