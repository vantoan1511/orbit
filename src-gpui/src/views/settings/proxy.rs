use gpui::assets::IconName;
use gpui::component::setting::{SettingField, SettingGroup, SettingItem, SettingPage};
use gpui::{Axis, Entity, SharedString, StyleRefinement};

use crate::OrbitShell;

pub(super) fn build_proxy_page(
    shell_entity: Entity<OrbitShell>,
    page_header_style: &StyleRefinement,
) -> SettingPage {
    let shell_enabled_get = shell_entity.clone();
    let shell_enabled_set = shell_entity.clone();

    let shell_http_get = shell_entity.clone();
    let shell_http_set = shell_entity.clone();

    let shell_https_get = shell_entity.clone();
    let shell_https_set = shell_entity.clone();

    let shell_no_proxy_get = shell_entity.clone();
    let shell_no_proxy_set = shell_entity;

    SettingPage::new("Network & Proxy")
        .icon(IconName::Globe)
        .resettable(true)
        .header_style(page_header_style)
        .group(
            SettingGroup::new()
                .title("HTTP / HTTPS Proxy")
                .item(
                    SettingItem::new(
                        "Enable Proxy",
                        SettingField::switch(
                            move |cx| shell_enabled_get.read(cx).settings.proxy_settings.enabled,
                            move |enabled, cx| {
                                shell_enabled_set.update(cx, |shell, cx| {
                                    let mut next = shell.settings.proxy_settings.clone();
                                    next.enabled = enabled;
                                    shell.set_proxy_settings(next, cx);
                                });
                            },
                        )
                        .default_value(false),
                    )
                    .description(
                        "Route outbound Kubernetes API requests through the configured proxy.",
                    ),
                )
                .item(
                    SettingItem::new(
                        "HTTP Proxy",
                        SettingField::input(
                            move |cx| {
                                SharedString::from(
                                    shell_http_get.read(cx).settings.proxy_settings.http_proxy.clone(),
                                )
                            },
                            move |val: SharedString, cx| {
                                shell_http_set.update(cx, |shell, cx| {
                                    let mut next = shell.settings.proxy_settings.clone();
                                    next.http_proxy = val.to_string();
                                    shell.set_proxy_settings(next, cx);
                                });
                            },
                        )
                        .default_value(SharedString::from("")),
                    )
                    .layout(Axis::Vertical)
                    .description("HTTP proxy URL (e.g. http://127.0.0.1:8080)."),
                )
                .item(
                    SettingItem::new(
                        "HTTPS Proxy",
                        SettingField::input(
                            move |cx| {
                                SharedString::from(
                                    shell_https_get
                                        .read(cx)
                                        .settings
                                        .proxy_settings
                                        .https_proxy
                                        .clone(),
                                )
                            },
                            move |val: SharedString, cx| {
                                shell_https_set.update(cx, |shell, cx| {
                                    let mut next = shell.settings.proxy_settings.clone();
                                    next.https_proxy = val.to_string();
                                    shell.set_proxy_settings(next, cx);
                                });
                            },
                        )
                        .default_value(SharedString::from("")),
                    )
                    .layout(Axis::Vertical)
                    .description("HTTPS proxy URL (e.g. https://127.0.0.1:8443)."),
                )
                .item(
                    SettingItem::new(
                        "No Proxy",
                        SettingField::input(
                            move |cx| {
                                SharedString::from(
                                    shell_no_proxy_get
                                        .read(cx)
                                        .settings
                                        .proxy_settings
                                        .no_proxy
                                        .clone(),
                                )
                            },
                            move |val: SharedString, cx| {
                                shell_no_proxy_set.update(cx, |shell, cx| {
                                    let mut next = shell.settings.proxy_settings.clone();
                                    next.no_proxy = val.to_string();
                                    shell.set_proxy_settings(next, cx);
                                });
                            },
                        )
                        .default_value(SharedString::from("")),
                    )
                    .layout(Axis::Vertical)
                    .description("Comma-separated hosts or CIDRs that bypass the proxy."),
                ),
        )
}
