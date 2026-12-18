use gpui::assets::IconName;
use gpui::component::{
    Sizable as _,
    button::{Button, ButtonVariants as _},
    setting::{SettingField, SettingGroup, SettingItem, SettingPage},
    switch::Switch,
    tag::Tag,
};
use gpui::{Axis, Entity, StyleRefinement, div, prelude::*};

use crate::OrbitShell;
use crate::theme::{OrbitTheme, apply_text_step};

pub(super) fn build_clusters_page(
    shell_entity: Entity<OrbitShell>,
    page_header_style: &StyleRefinement,
) -> SettingPage {
    let shell_add = shell_entity.clone();
    let shell_list = shell_entity;

    SettingPage::new("Clusters")
        .icon(IconName::Server)
        .resettable(false)
        .header_style(page_header_style)
        .group(
            SettingGroup::new()
                .title("Kubeconfig Management")
                .item(
                    SettingItem::new(
                        "Add Kubeconfig",
                        SettingField::render(move |_, _, _cx| {
                            let shell_btn = shell_add.clone();
                            Button::new("settings-add-kubeconfig-btn")
                                .label("Add Kubeconfig")
                                .primary()
                                .xsmall()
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
            SettingGroup::new().title("Discovered Clusters").item(
                SettingItem::new(
                    "Cluster Contexts",
                    SettingField::render(move |_, _, cx| {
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
                                let safe_mode = cluster.safe_mode;
                                let shell_toggle = shell_list.clone();

                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_1p5()
                                            .child(super::render_mono_value(theme, display_name))
                                            .when(is_active, |el| {
                                                el.child(Tag::success().xsmall().child("Active"))
                                            })
                                            .when(safe_mode, |el| {
                                                el.child(Tag::warning().xsmall().child("Safe Mode"))
                                            }),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_1p5()
                                            .child(
                                                apply_text_step(div(), theme.typography.size_xs)
                                                    .text_color(theme.text.muted)
                                                    .child("Safe Mode"),
                                            )
                                            .child(
                                                Switch::new(("cluster-safe-mode-switch", idx))
                                                    .checked(safe_mode)
                                                    .on_click(move |checked, _window, cx| {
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
                            }))
                    }),
                )
                .layout(Axis::Vertical)
                .description("Clusters discovered from default and custom kubeconfig files."),
            ),
        )
}
