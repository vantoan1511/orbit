use gpui::{Entity, StyleRefinement, px};
use lucide_icons::Icon as LucideIcon;
use orbit_ui::{SettingsField, SettingsGroup, SettingsItem, SettingsPage};

use crate::OrbitShell;
use crate::icons::render_icon;
use crate::theme::OrbitTheme;

pub(super) fn build_notifications_page(
    shell_entity: Entity<OrbitShell>,
    page_header_style: &StyleRefinement,
    theme: &OrbitTheme,
) -> SettingsPage {
    let shell_toasts_get = shell_entity.clone();
    let shell_toasts_set = shell_entity.clone();

    let shell_success_get = shell_entity.clone();
    let shell_success_set = shell_entity.clone();

    let shell_error_get = shell_entity.clone();
    let shell_error_set = shell_entity.clone();

    let shell_updates_get = shell_entity.clone();
    let shell_updates_set = shell_entity;

    SettingsPage::new("Notifications")
        .icon(render_icon(LucideIcon::Bell, px(15.0), theme.text.secondary))
        .resettable(true)
        .header_style(page_header_style)
        .group(
            SettingsGroup::new()
                .title("Toast Notifications")
                .item(
                    SettingsItem::new(
                        "Enable Toast Popups",
                        SettingsField::switch(
                            move |cx| {
                                shell_toasts_get
                                    .read(cx)
                                    .settings
                                    .notification_preferences
                                    .enable_toasts
                            },
                            move |enabled, cx| {
                                shell_toasts_set.update(cx, |shell, cx| {
                                    let mut next = shell.settings.notification_preferences.clone();
                                    next.enable_toasts = enabled;
                                    shell.set_notification_preferences(next, cx);
                                });
                            },
                        )
                        .default_value(true),
                    )
                    .description("Master toggle for in-app operational toast notifications."),
                )
                .item(
                    SettingsItem::new(
                        "Notify on Success",
                        SettingsField::switch(
                            move |cx| {
                                shell_success_get
                                    .read(cx)
                                    .settings
                                    .notification_preferences
                                    .notify_on_success
                            },
                            move |enabled, cx| {
                                shell_success_set.update(cx, |shell, cx| {
                                    let mut next = shell.settings.notification_preferences.clone();
                                    next.notify_on_success = enabled;
                                    shell.set_notification_preferences(next, cx);
                                });
                            },
                        )
                        .default_value(true),
                    )
                    .description("Show toast confirmations when workload actions succeed."),
                )
                .item(
                    SettingsItem::new(
                        "Notify on Error",
                        SettingsField::switch(
                            move |cx| {
                                shell_error_get
                                    .read(cx)
                                    .settings
                                    .notification_preferences
                                    .notify_on_error
                            },
                            move |enabled, cx| {
                                shell_error_set.update(cx, |shell, cx| {
                                    let mut next = shell.settings.notification_preferences.clone();
                                    next.notify_on_error = enabled;
                                    shell.set_notification_preferences(next, cx);
                                });
                            },
                        )
                        .default_value(true),
                    )
                    .description("Show toast alerts when cluster or workload operations fail."),
                )
                .item(
                    SettingsItem::new(
                        "Notify on Updates",
                        SettingsField::switch(
                            move |cx| {
                                shell_updates_get
                                    .read(cx)
                                    .settings
                                    .notification_preferences
                                    .notify_on_updates
                            },
                            move |enabled, cx| {
                                shell_updates_set.update(cx, |shell, cx| {
                                    let mut next = shell.settings.notification_preferences.clone();
                                    next.notify_on_updates = enabled;
                                    shell.set_notification_preferences(next, cx);
                                });
                            },
                        )
                        .default_value(true),
                    )
                    .description("Show notifications when a new Orbit version is available."),
                ),
        )
}
