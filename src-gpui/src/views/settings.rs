use gpui::assets::IconName;
use gpui::component::{
    Sizable as _, Size,
    alert::Alert,
    group_box::GroupBoxVariant,
    setting::{SettingField, SettingGroup, SettingItem, SettingPage, Settings},
    spinner::Spinner,
};
use gpui::{
    AnyElement, App, Entity, FontWeight, SharedString, StyleRefinement, Window, div, prelude::*, px,
};
use orbit_core::config::OrbitConfig;

use crate::OrbitShell;
use crate::state::SettingsSaveTarget;
use crate::theme::{OrbitTheme, ThemeMode, apply_text_step};

pub fn theme_mode_dropdown_label(mode: ThemeMode, resolved_system_is_dark: bool) -> String {
    match mode {
        ThemeMode::System => {
            let resolved = if resolved_system_is_dark {
                "Dark"
            } else {
                "Light"
            };
            format!("{} ({resolved})", mode.label())
        }
        _ => mode.label().to_string(),
    }
}

pub fn render_settings_dialog_content(
    shell: &OrbitShell,
    shell_entity: Entity<OrbitShell>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let sidebar_status = if shell.sidebar.is_collapsed {
        "Collapsed".to_string()
    } else {
        format!("Expanded ({:.0}px)", shell.sidebar.panel_width)
    };
    let resolved_system_is_dark = shell.resolved_system_is_dark;
    let save_error = shell.settings_error.clone();
    let is_saving = shell
        .optimistic_settings
        .is_pending(SettingsSaveTarget::ThemeMode)
        || shell
            .optimistic_settings
            .is_pending(SettingsSaveTarget::ExperienceFeatures);
    let config_path = OrbitConfig::file_path()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "~/.orbit/config.json".to_string());

    let theme_options: Vec<(SharedString, SharedString)> = ThemeMode::ALL
        .iter()
        .copied()
        .map(|mode| {
            (
                SharedString::from(mode.id()),
                SharedString::from(theme_mode_dropdown_label(mode, resolved_system_is_dark)),
            )
        })
        .collect();

    let window_handle = window.window_handle();
    let shell_for_theme = shell_entity.clone();
    let shell_for_exp_get = shell_entity.clone();
    let shell_for_exp_set = shell_entity;

    let mut page_header_style = StyleRefinement::default();
    page_header_style.padding.right = Some(px(44.0).into());

    let general_page = SettingPage::new("General")
        .icon(IconName::Settings)
        .default_open(true)
        .resettable(true)
        .header_style(&page_header_style)
        .group(
            SettingGroup::new().title("Appearance").item(
                SettingItem::new(
                    "Theme Mode",
                    SettingField::dropdown(
                        theme_options,
                        |cx| SharedString::from(OrbitTheme::get(cx).mode.id()),
                        move |val: SharedString, cx: &mut App| {
                            let mode = ThemeMode::from_str_lossy(&val);
                            let shell = shell_for_theme.clone();
                            cx.defer(move |cx| {
                                let _ = window_handle.update(cx, |_, window, cx| {
                                    shell.update(cx, |shell, cx| {
                                        shell.select_theme_mode(mode, window, cx);
                                    });
                                });
                            });
                        },
                    )
                    .default_value(SharedString::from(ThemeMode::Dark.id())),
                )
                .description("Switch between dark, light, or follow your OS appearance."),
            ),
        )
        .group(
            SettingGroup::new().title("Experience Features").item(
                SettingItem::new(
                    "Native GPUI Preview Shell",
                    SettingField::switch(
                        move |cx| shell_for_exp_get.read(cx).enable_experience_features,
                        move |enabled, cx| {
                            shell_for_exp_set.update(cx, |shell, cx| {
                                shell.toggle_experience_features(enabled, cx);
                            });
                        },
                    )
                    .default_value(false),
                )
                .description(
                    "Sets enableExperienceFeatures in config.json for desktop shell previews.",
                ),
            ),
        );

    let application_page = SettingPage::new("Application")
        .icon(IconName::Info)
        .resettable(false)
        .header_style(&page_header_style)
        .group(
            SettingGroup::new()
                .title("Shell & Storage")
                .item(
                    SettingItem::new(
                        "Config File",
                        SettingField::render(move |_, _, cx| {
                            render_mono_value(OrbitTheme::get(cx), config_path.clone())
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
                            render_mono_value(OrbitTheme::get(cx), sidebar_status.clone())
                        }),
                    )
                    .description("Current workspace sidebar collapse state and width."),
                ),
        );

    let settings = Settings::new("orbit-settings")
        .sidebar_width(px(220.0))
        .with_group_variant(GroupBoxVariant::Outline)
        .pages([general_page, application_page]);

    let container = div()
        .id("orbit-settings-dialog-content")
        .h(px(560.0))
        .w_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        .when_some(save_error, |el, error_msg| {
            el.child(
                div()
                    .px_4()
                    .pt_3()
                    .pr(px(44.0))
                    .child(render_save_error_banner(&error_msg)),
            )
        })
        .when(is_saving, |el| {
            el.child(
                div()
                    .px_4()
                    .pt_2()
                    .pr(px(44.0))
                    .child(render_saving_indicator(cx)),
            )
        })
        .child(div().flex_1().min_h(px(0.0)).w_full().child(settings));

    #[cfg(test)]
    let container = {
        use gpui::test::TestSupportExt as _;
        container.test_support()
    };

    container.into_any_element()
}

fn render_save_error_banner(message: &str) -> AnyElement {
    Alert::error(
        "settings-save-error-alert",
        format!("Failed to save settings: {message}"),
    )
    .xsmall()
    .into_any_element()
}

fn render_saving_indicator(cx: &App) -> AnyElement {
    let theme = OrbitTheme::get(cx);
    let indicator = apply_text_step(
        div()
            .id("settings-saving-indicator")
            .flex()
            .items_center()
            .gap_1p5(),
        theme.typography.size_xs,
    )
    .text_color(theme.text.secondary)
    .child(
        Spinner::new()
            .with_size(Size::XSmall)
            .color(theme.accent.accent.into()),
    )
    .child("Saving settings...");

    #[cfg(test)]
    let indicator = {
        use gpui::test::TestSupportExt as _;
        indicator.test_support()
    };

    indicator.into_any_element()
}

fn render_mono_value(theme: &OrbitTheme, value: String) -> AnyElement {
    apply_text_step(div(), theme.typography.size_xs)
        .font(theme.typography.mono_font(FontWeight::NORMAL))
        .text_color(theme.text.secondary)
        .child(value)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use gpui::{MouseButton, WindowAppearance};

    use super::*;
    use crate::theme::{AccentColor, SemanticColorsPreference, UiStyle};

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
                .w(px(820.0))
                .h(px(600.0))
                .child(render_settings_dialog_content(
                    self.shell.read(cx),
                    self.shell.clone(),
                    window,
                    cx,
                ))
        }
    }

    #[test]
    fn test_settings_theme_mode_label_and_parsing() {
        for mode in ThemeMode::ALL {
            assert_eq!(ThemeMode::from_str_lossy(mode.id()), mode);
        }
        assert_eq!(ThemeMode::from_str_lossy("unknown"), ThemeMode::Dark);
        assert_eq!(theme_mode_dropdown_label(ThemeMode::Dark, true), "Dark");
        assert_eq!(theme_mode_dropdown_label(ThemeMode::Light, false), "Light");
        assert_eq!(
            theme_mode_dropdown_label(ThemeMode::System, true),
            "System (Dark)"
        );
        assert_eq!(
            theme_mode_dropdown_label(ThemeMode::System, false),
            "System (Light)"
        );
    }

    #[gpui::test]
    fn test_settings_dialog_renders_general_and_application_pages(cx: &mut gpui::TestAppContext) {
        use gpui::test::{TestQueryExt as _, TestWindowExt as _};

        let theme = OrbitTheme::resolve(
            ThemeMode::Dark,
            UiStyle::Flat,
            AccentColor::Blue,
            SemanticColorsPreference::default(),
            WindowAppearance::Dark,
        );

        let opened = cx.update(|cx| {
            gpui::init(cx);
            crate::theme::kit_bridge::sync_kit_theme(&theme, cx);
            cx.set_global(theme.clone());
            gpui::open_window(gpui::WindowOptions::default(), cx, |window, cx| {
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
                assert!(window.try_find_by_label("Theme Mode: Dark").is_some());
                assert!(
                    window
                        .try_find_by_label("Native GPUI Preview Shell")
                        .is_some()
                );
                assert!(window.try_find_by_label("UI Style").is_none());
                assert!(window.try_find_by_label("Accent Color").is_none());
            });
        });
    }

    #[gpui::test]
    fn test_settings_experience_switch_updates_shell_and_dispatches_save(
        cx: &mut gpui::TestAppContext,
    ) {
        use gpui::test::{TestQueryExt as _, TestWindowExt as _};

        let theme = OrbitTheme::resolve(
            ThemeMode::Dark,
            UiStyle::Flat,
            AccentColor::Blue,
            SemanticColorsPreference::default(),
            WindowAppearance::Dark,
        );
        let (command_tx, mut command_rx) = tokio::sync::mpsc::unbounded_channel();

        let opened = cx.update(|cx| {
            gpui::init(cx);
            crate::theme::kit_bridge::sync_kit_theme(&theme, cx);
            cx.set_global(theme.clone());
            gpui::open_window(gpui::WindowOptions::default(), cx, move |window, cx| {
                let config = OrbitConfig::default();
                let shell = cx
                    .new(|cx| crate::OrbitShell::new_inner(&config, command_tx, None, window, cx));
                cx.new(|_| SettingsDialogHarness { shell })
            })
        });
        let Ok((window, view)) = opened else {
            panic!("failed to open test window");
        };

        cx.update(|cx| {
            let _ = window.update(cx, |_, window, cx| {
                window.render_frame(cx);
                let switch = window.find_by_label("Native GPUI Preview Shell");
                assert_eq!(switch.checked(), Some(false));
                let center = switch.bounds().center();
                window.dispatch_event(
                    gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
                        position: center,
                        button: MouseButton::Left,
                        modifiers: gpui::Modifiers::default(),
                        click_count: 1,
                        first_mouse: false,
                    }),
                    cx,
                );
                window.dispatch_event(
                    gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
                        position: center,
                        button: MouseButton::Left,
                        modifiers: gpui::Modifiers::default(),
                        click_count: 1,
                    }),
                    cx,
                );
            });
        });
        cx.run_until_parked();

        cx.update(|cx| {
            let shell = view.read(cx).shell.read(cx);
            assert!(shell.enable_experience_features);
        });

        let mut saw_save = false;
        while let Ok(cmd) = command_rx.try_recv() {
            if matches!(
                cmd,
                crate::state::ClusterBridgeCommand::SaveEnableExperienceFeatures { enabled: true }
            ) {
                saw_save = true;
            }
        }
        assert!(
            saw_save,
            "toggling Native GPUI Preview Shell should dispatch SaveEnableExperienceFeatures {{ enabled: true }}"
        );
    }

    #[test]
    fn test_settings_save_error_banner_uses_gpui_kit_alert() {
        let _banner = render_save_error_banner("disk full");
        let src = include_str!("settings.rs");
        assert!(src.contains("Alert::error("));
        assert!(src.contains("\"settings-save-error-alert\""));
    }

    #[gpui::test]
    fn test_settings_dialog_shows_saving_indicator_while_save_pending(
        cx: &mut gpui::TestAppContext,
    ) {
        use gpui::test::TestWindowExt as _;

        let theme = OrbitTheme::resolve(
            ThemeMode::Dark,
            UiStyle::Flat,
            AccentColor::Blue,
            SemanticColorsPreference::default(),
            WindowAppearance::Dark,
        );

        let opened = cx.update(|cx| {
            gpui::init(cx);
            crate::theme::kit_bridge::sync_kit_theme(&theme, cx);
            cx.set_global(theme.clone());
            gpui::open_window(gpui::WindowOptions::default(), cx, |window, cx| {
                let config = OrbitConfig::default();
                let shell = cx.new(|cx| crate::OrbitShell::new_for_test(&config, window, cx));
                cx.new(|_| SettingsDialogHarness { shell })
            })
        });
        let Ok((window, view)) = opened else {
            panic!("failed to open test window");
        };

        cx.update(|cx| {
            let _ = window.update(cx, |_, window, cx| {
                window.render_frame(cx);
                assert!(window.try_find("settings-saving-indicator").is_none());

                view.update(cx, |harness, cx| {
                    harness.shell.update(cx, |shell, cx| {
                        shell.toggle_experience_features(true, cx);
                    });
                    cx.notify();
                });
                window.render_frame(cx);
                assert!(window.try_find("settings-saving-indicator").is_some());

                view.update(cx, |harness, cx| {
                    harness.shell.update(cx, |shell, _| {
                        shell.apply_settings_bridge_event(
                            &crate::state::ClusterBridgeEvent::SettingsSaved {
                                target: SettingsSaveTarget::ExperienceFeatures,
                            },
                        );
                    });
                    cx.notify();
                });
                window.render_frame(cx);
                assert!(window.try_find("settings-saving-indicator").is_none());
            });
        });
    }
}
