use gpui::assets::IconName;
use gpui::component::setting::{SettingField, SettingGroup, SettingItem, SettingPage};
use gpui::{App, Entity, SharedString, StyleRefinement, Window};

use crate::OrbitShell;
use crate::theme::{OrbitTheme, ThemeMode};

pub(super) fn build_appearance_page(
    resolved_system_is_dark: bool,
    shell_entity: Entity<OrbitShell>,
    window: &Window,
    page_header_style: &StyleRefinement,
) -> SettingPage {
    let theme_options: Vec<(SharedString, SharedString)> = ThemeMode::ALL
        .iter()
        .copied()
        .map(|mode| {
            (
                SharedString::from(mode.id()),
                SharedString::from(super::theme_mode_dropdown_label(
                    mode,
                    resolved_system_is_dark,
                )),
            )
        })
        .collect();

    let window_handle = window.window_handle();
    let shell_for_theme = shell_entity;

    SettingPage::new("Appearance")
        .icon(IconName::Palette)
        .resettable(true)
        .header_style(page_header_style)
        .group(
            SettingGroup::new().title("Theme").item(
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
}
