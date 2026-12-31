mod about;
mod appearance;
mod clusters;
mod general;
mod notifications;
mod proxy;
mod shortcuts;

use gpui::{AnyElement, App, Entity, FontWeight, StyleRefinement, Window, div, prelude::*, px};
use orbit_ui::SettingsLayout;

use crate::OrbitShell;
use crate::theme::{OrbitTheme, apply_text_step};

pub(crate) fn settings_dialog_height_px(viewport_height: f32) -> f32 {
    let max_fit = (viewport_height - 96.0).max(360.0);
    (viewport_height * 0.82).clamp(560.0, 920.0).min(max_fit)
}

#[cfg(test)]
pub(super) fn attach_settings_test_support(layout: SettingsLayout) -> SettingsLayout {
    layout.decorate_element(|el, label| {
        use gpui::test::TestSupportExt as _;
        el.aria_label(label.to_string())
            .test_support()
            .into_any_element()
    })
}

pub fn render_settings_dialog_content(
    shell: &OrbitShell,
    shell_entity: Entity<OrbitShell>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let save_error = shell.settings_error.clone();
    let is_saving = shell.optimistic_settings.has_any_pending();
    let theme = OrbitTheme::get(cx);

    let mut page_header_style = StyleRefinement::default();
    page_header_style.padding.right = Some(px(44.0).into());

    let pages = [
        general::build_general_page(
            shell_entity.clone(),
            shell.install_channel.is_store_managed(),
            &page_header_style,
            theme,
        ),
        appearance::build_appearance_page(
            shell_entity.clone(),
            &shell.installed_font_names,
            &shell.settings.mono_font_family,
            &shell.mono_font_scroll_handle,
            window,
            &page_header_style,
            theme,
        ),
        notifications::build_notifications_page(shell_entity.clone(), &page_header_style, theme),
        proxy::build_proxy_page(shell_entity.clone(), &page_header_style, theme),
        shortcuts::build_shortcuts_page(shell_entity.clone(), &page_header_style, theme),
        clusters::build_clusters_page(shell_entity.clone(), &page_header_style, theme),
        about::build_about_page(shell, shell_entity, &page_header_style, theme),
    ];

    let dialog_height = settings_dialog_height_px(f32::from(window.viewport_size().height));
    let settings = SettingsLayout::new("orbit-settings")
        .sidebar_width(px(240.0))
        .pages(pages);

    #[cfg(test)]
    let settings = attach_settings_test_support(settings);

    let container = div()
        .id("orbit-settings-dialog-content")
        .relative()
        .h(px(dialog_height))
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
        .child(div().flex_1().min_h(px(0.0)).w_full().child(settings))
        .when(is_saving, |el| {
            el.child(
                div()
                    .absolute()
                    .top_3()
                    .right(px(48.0))
                    .child(render_saving_indicator(cx)),
            )
        });

    #[cfg(test)]
    let container = {
        use gpui::test::TestSupportExt as _;
        container.test_support()
    };

    container.into_any_element()
}

fn render_save_error_banner(message: &str) -> AnyElement {
    orbit_ui::Alert::danger(
        "settings-save-error-alert",
        format!("Failed to save settings: {message}"),
    )
    .size(orbit_ui::AlertSize::Sm)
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
        orbit_ui::Spinner::new()
            .id("settings-saving-spinner")
            .size(orbit_ui::SpinnerSize::Xs)
            .color(theme.accent.accent),
    )
    .child("Saving settings...");

    #[cfg(test)]
    let indicator = {
        use gpui::test::TestSupportExt as _;
        indicator.test_support()
    };

    indicator.into_any_element()
}

pub(super) fn render_mono_value(theme: &OrbitTheme, value: String) -> AnyElement {
    apply_text_step(div(), theme.typography.size_xs)
        .font(theme.typography.mono_font(FontWeight::NORMAL))
        .text_color(theme.text.secondary)
        .child(value)
        .into_any_element()
}

#[cfg(test)]
#[path = "../../tests/settings.rs"]
mod tests;
