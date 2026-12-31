use gpui::{Axis, Entity, StyleRefinement, div, prelude::*, px};
use lucide_icons::Icon as LucideIcon;
use orbit_ui::{
    Badge, BadgeSize, Button, ButtonSize, ButtonVariant, SettingsField, SettingsGroup,
    SettingsItem, SettingsPage, StatusTone, Switch,
};

use crate::OrbitShell;
use crate::components::parse_hex_color;
use crate::icons::render_icon;
use crate::theme::{OrbitTheme, apply_text_step};

pub(super) fn build_clusters_page(
    shell_entity: Entity<OrbitShell>,
    page_header_style: &StyleRefinement,
    theme: &OrbitTheme,
) -> SettingsPage {
    let shell_add = shell_entity.clone();
    let shell_list = shell_entity;

    SettingsPage::new("Clusters")
        .icon(render_icon(
            LucideIcon::Server,
            px(15.0),
            theme.text.secondary,
        ))
        .resettable(false)
        .header_style(page_header_style)
        .group(
            SettingsGroup::new()
                .title("Kubeconfig Management")
                .item(
                    SettingsItem::new(
                        "Add Kubeconfig",
                        SettingsField::render(move |_, _, _cx| {
                            let shell_btn = shell_add.clone();
                            Button::new("settings-add-kubeconfig-btn", "Add Kubeconfig")
                                .variant(ButtonVariant::Primary)
                                .size(ButtonSize::Xs)
                                .on_click(move |_, window, cx| {
                                    shell_btn.update(cx, |shell, cx| {
                                        shell.close_settings_dialog(window, cx);
                                        shell.open_add_cluster_modal(window, cx);
                                    });
                                })
                        }),
                    )
                    .description(
                        "Import a kubeconfig file or paste YAML to register new Kubernetes clusters.",
                    ),
                ),
        )
        .group(
            SettingsGroup::new().title("Discovered Clusters").item(
                SettingsItem::new(
                    "Cluster Contexts",
                    SettingsField::render(move |_, _, cx| {
                        let theme = OrbitTheme::get(cx);
                        let shell = shell_list.read(cx);
                        let active_id = shell.state.active_cluster_id.clone();
                        let clusters = shell.state.clusters.clone();

                        div()
                            .flex()
                            .flex_col()
                            .gap_1p5()
                            .when(clusters.is_empty(), |el| {
                                el.child(
                                    apply_text_step(div(), theme.typography.size_xs)
                                        .text_color(theme.text.muted)
                                        .child("No clusters discovered yet."),
                                )
                            })
                            .children(clusters.into_iter().enumerate().map(|(idx, cluster)| {
                                let is_active = active_id.as_deref() == Some(cluster.id.as_str());
                                let display_name = cluster
                                    .alias
                                    .clone()
                                    .filter(|a| !a.trim().is_empty())
                                    .unwrap_or_else(|| cluster.name.clone());
                                let cluster_id = cluster.id.clone();
                                let edit_cluster_id = cluster.id.clone();
                                let color_dot = cluster.color.as_deref().and_then(parse_hex_color);
                                let tags = cluster.tags;
                                let safe_mode = cluster.safe_mode;
                                let shell_toggle = shell_list.clone();
                                let shell_edit = shell_list.clone();

                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .flex_wrap()
                                            .gap_1p5()
                                            .min_w_0()
                                            .when_some(color_dot, |el, dot| {
                                                el.child(
                                                    div()
                                                        .size(px(8.0))
                                                        .rounded_full()
                                                        .flex_shrink_0()
                                                        .bg(dot),
                                                )
                                            })
                                            .child(super::render_mono_value(theme, display_name))
                                            .when(is_active, |el| {
                                                el.child(
                                                    Badge::new("Active")
                                                        .tone(StatusTone::Success)
                                                        .size(BadgeSize::Xs),
                                                )
                                            })
                                            .when(safe_mode, |el| {
                                                el.child(
                                                    Badge::new("Safe Mode")
                                                        .tone(StatusTone::Warning)
                                                        .size(BadgeSize::Xs),
                                                )
                                            })
                                            .children(tags.into_iter().take(3).map(|tag| {
                                                Badge::new(tag)
                                                    .tone(StatusTone::Neutral)
                                                    .size(BadgeSize::Xs)
                                            })),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_1p5()
                                                    .child(
                                                        apply_text_step(
                                                            div(),
                                                            theme.typography.size_xs,
                                                        )
                                                        .text_color(theme.text.muted)
                                                        .child("Safe Mode"),
                                                    )
                                                    .child(
                                                        Switch::new(
                                                            ("cluster-safe-mode-switch", idx),
                                                            safe_mode,
                                                        )
                                                        .on_toggle(move |checked, _window, cx| {
                                                            let enabled = *checked;
                                                            let target_id = cluster_id.clone();
                                                            shell_toggle.update(cx, |shell, cx| {
                                                                shell.toggle_cluster_safe_mode(
                                                                    &target_id, enabled, cx,
                                                                );
                                                            });
                                                        }),
                                                    ),
                                            )
                                            .child(
                                                Button::new(
                                                    ("settings-edit-cluster-btn", idx),
                                                    "Edit",
                                                )
                                                .variant(ButtonVariant::Outline)
                                                .size(ButtonSize::Xs)
                                                .on_click(move |_, window, cx| {
                                                    let target_id = edit_cluster_id.clone();
                                                    shell_edit.update(cx, |shell, cx| {
                                                        shell.close_settings_dialog(window, cx);
                                                        shell.open_edit_cluster_modal(
                                                            &target_id, window, cx,
                                                        );
                                                    });
                                                }),
                                            ),
                                    )
                            }))
                    }),
                )
                .layout(Axis::Vertical)
                .description("Clusters discovered from default and custom kubeconfig files."),
            ),
        )
}
