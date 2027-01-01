use gpui::{
    Anchor, AnyElement, Context, CursorStyle, FontWeight, MouseButton, Rgba, SharedString, div,
    prelude::*, px, relative,
};
use lucide_icons::Icon as LucideIcon;
use orbit_ui::{DropdownMenu, Input, MenuItem};

use super::super::*;
use crate::components::ActiveShellDrawer;
use crate::icons::render_icon;
use crate::navigation::{ACTIVITY_BAR_WIDTH, SidebarCategory, WorkspaceView};
use crate::state::ClusterConnectionState;
use crate::theme::{OrbitTheme, apply_text_step};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ClusterMenuEntry {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) is_active: bool,
    pub(crate) is_connected: bool,
}

pub(crate) fn partition_clusters_for_menu(
    clusters: &[orbit_core::kubernetes::models::ClusterInfo],
    active_cluster_id: Option<&str>,
    connected_ids: &std::collections::HashSet<&str>,
) -> (Vec<ClusterMenuEntry>, Vec<ClusterMenuEntry>) {
    let mut connected = Vec::new();
    let mut available = Vec::new();
    for c in clusters {
        let is_active = active_cluster_id == Some(c.id.as_str());
        let is_connected = connected_ids.contains(c.id.as_str());
        let entry = ClusterMenuEntry {
            id: c.id.clone(),
            label: cluster_display_label(c),
            is_active,
            is_connected,
        };
        if is_connected {
            connected.push(entry);
        } else {
            available.push(entry);
        }
    }
    (connected, available)
}

impl OrbitShell {
    pub(crate) fn render_workspace_sidebar(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = OrbitTheme::get(cx).clone();
        let is_collapsed = self.sidebar.is_collapsed;
        let is_connected = matches!(
            self.state.connection_state,
            ClusterConnectionState::Connected { .. }
        );

        let resources_group =
            self.render_resources_sidebar_group(is_collapsed, is_connected, &theme, cx);
        let custom_resources_group =
            self.render_custom_resources_sidebar_group(is_collapsed, is_connected, &theme, cx);
        let footer = self.render_sidebar_footer(is_collapsed, &theme, cx);

        let sidebar_width = if is_collapsed {
            px(ACTIVITY_BAR_WIDTH)
        } else {
            px(self.sidebar.panel_width)
        };

        let sidebar = div()
            .id("orbit-workspace-sidebar")
            .w(sidebar_width)
            .h_full()
            .flex()
            .flex_col()
            .bg(theme.surface.bg_sidebar)
            .border_r_1()
            .border_color(theme.border.default)
            .when(!is_collapsed, |s| {
                s.child(
                    div()
                        .w_full()
                        .p_2()
                        .flex_shrink_0()
                        .child(self.render_cluster_dropdown_header(&theme, cx)),
                )
            })
            .child(
                div()
                    .id("orbit-sidebar-scroll-body")
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .overflow_y_scroll()
                    .px_2()
                    .py_1()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(resources_group)
                    .when(is_connected, |s| s.child(custom_resources_group)),
            )
            .child(
                div()
                    .w_full()
                    .p_2()
                    .border_t_1()
                    .border_color(theme.border.subtle)
                    .flex_shrink_0()
                    .child(footer),
            );

        div()
            .id("orbit-sidebar-container")
            .relative()
            .flex_shrink_0()
            .h_full()
            .flex()
            .child(sidebar)
            .when(!is_collapsed, |el| {
                el.child(
                    div()
                        .id("sidebar-resize-handle")
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .right_0()
                        .w(px(6.0))
                        .cursor(CursorStyle::ResizeLeftRight)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _event, _window, cx| {
                                this.sidebar.begin_resize();
                                cx.notify();
                            }),
                        ),
                )
            })
            .into_any_element()
    }

    fn render_cluster_dropdown_header(
        &self,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (active_label, status_label, badge_bg, badge_fg, badge_icon) =
            self.cluster_header_presentation(theme);
        let connected_set: std::collections::HashSet<&str> = self
            .state
            .connected_clusters
            .keys()
            .map(String::as_str)
            .collect();
        let (connected_entries, available_entries) = partition_clusters_for_menu(
            &self.state.clusters,
            self.state.active_cluster_id.as_deref(),
            &connected_set,
        );
        let has_any_clusters = !connected_entries.is_empty() || !available_entries.is_empty();
        let active_cluster_id_for_menu = self.state.active_cluster_id.clone();
        let has_active_cluster = active_cluster_id_for_menu.is_some();
        let can_reconnect = has_active_cluster
            && !matches!(
                self.state.connection_state,
                ClusterConnectionState::Connecting { .. }
            );
        let entity = cx.entity().clone();
        let hover_bg = theme.surface.bg_hover;

        let header = div()
            .w_full()
            .px_2()
            .py_1p5()
            .rounded(theme.style.radius_control)
            .flex()
            .items_center()
            .gap_2()
            .cursor_pointer()
            .hover(move |s| s.bg(hover_bg))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size_8()
                    .rounded(theme.style.radius_control)
                    .flex_shrink_0()
                    .bg(badge_bg)
                    .text_color(badge_fg)
                    .child(render_icon(
                        badge_icon.unwrap_or(LucideIcon::Server),
                        px(16.0),
                        badge_fg,
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_0()
                    .flex_1()
                    .min_w_0()
                    .line_height(relative(1.25))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text.primary)
                            .truncate()
                            .child(active_label),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.text.muted)
                            .truncate()
                            .child(status_label),
                    ),
            )
            .child(render_icon(
                LucideIcon::ChevronsUpDown,
                px(14.0),
                theme.text.muted,
            ));

        DropdownMenu::new(
            "sidebar-cluster-switcher-menu",
            header,
            move |mut menu, _window, cx| {
                let orbit_theme = OrbitTheme::get(cx).clone();
                if !connected_entries.is_empty() {
                    menu = menu.label(format!("CONNECTED ({})", connected_entries.len()));
                    let success_color = orbit_theme.semantic.success.solid;
                    let muted_color = orbit_theme.text.muted;
                    for (idx, entry) in connected_entries.iter().enumerate() {
                        let select_entity = entity.clone();
                        let disconnect_entity = entity.clone();
                        let switch_id = entry.id.clone();
                        let disconnect_id = entry.id.clone();
                        let label = entry.label.clone();
                        let is_active = entry.is_active;
                        let icon = if is_active {
                            LucideIcon::Check
                        } else {
                            LucideIcon::Server
                        };
                        let icon_color = if is_active {
                            orbit_theme.accent.accent
                        } else {
                            orbit_theme.text.muted
                        };
                        let primary_fg = orbit_theme.text.primary;
                        menu = menu.item(
                            MenuItem::element(move |_window, _cx| {
                                let disconnect_entity = disconnect_entity.clone();
                                let disconnect_id = disconnect_id.clone();
                                div()
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        div()
                                            .flex()
                                            .flex_1()
                                            .min_w_0()
                                            .items_center()
                                            .gap_1p5()
                                            .child(render_icon(icon, px(13.0), icon_color))
                                            .child(
                                                div()
                                                    .size(px(6.0))
                                                    .rounded_full()
                                                    .flex_shrink_0()
                                                    .bg(success_color),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(primary_fg)
                                                    .truncate()
                                                    .child(label.clone()),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .id(("menu-disconnect-cluster", idx))
                                            .p_0p5()
                                            .rounded(px(4.0))
                                            .cursor_pointer()
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                move |_, _window, cx| {
                                                    cx.stop_propagation();
                                                    disconnect_entity.update(cx, |shell, cx| {
                                                        shell.disconnect_cluster_by_id(
                                                            &disconnect_id,
                                                            cx,
                                                        );
                                                    });
                                                },
                                            )
                                            .child(render_icon(
                                                LucideIcon::Unplug,
                                                px(13.0),
                                                muted_color,
                                            )),
                                    )
                                    .into_any_element()
                            })
                            .on_click(move |_window, cx| {
                                select_entity.update(cx, |shell, cx| {
                                    shell.select_cluster(&switch_id, cx);
                                });
                            }),
                        );
                    }
                    if !available_entries.is_empty() {
                        menu = menu.separator().label("AVAILABLE");
                    }
                }

                for entry in &available_entries {
                    let select_entity = entity.clone();
                    let cluster_id = entry.id.clone();
                    let icon = if entry.is_active {
                        LucideIcon::Check
                    } else {
                        LucideIcon::Server
                    };
                    let icon_color = if entry.is_active {
                        orbit_theme.accent.accent
                    } else {
                        orbit_theme.text.muted
                    };
                    menu = menu.item(
                        MenuItem::new(SharedString::from(entry.label.clone()))
                            .icon(move |_, _| {
                                render_icon(icon, px(13.0), icon_color).into_any_element()
                            })
                            .on_click(move |_window, cx| {
                                select_entity.update(cx, |shell, cx| {
                                    shell.select_cluster(&cluster_id, cx);
                                });
                            }),
                    );
                }

                if let Some(active_id) = active_cluster_id_for_menu.clone() {
                    let reconnect_entity = entity.clone();
                    let edit_entity = entity.clone();
                    let disconnect_entity = entity.clone();
                    let muted = orbit_theme.text.muted;
                    let disabled_fg = orbit_theme.text.disabled;
                    menu = menu
                        .separator()
                        .item(
                            MenuItem::new("Reconnect")
                                .icon(move |_, _| {
                                    render_icon(
                                        LucideIcon::RefreshCw,
                                        px(13.0),
                                        if can_reconnect { muted } else { disabled_fg },
                                    )
                                    .into_any_element()
                                })
                                .disabled(!can_reconnect)
                                .on_click(move |_window, cx| {
                                    reconnect_entity.update(cx, |shell, cx| {
                                        shell.reconnect_cluster(cx);
                                    });
                                }),
                        )
                        .item(
                            MenuItem::new("Edit Active Cluster")
                                .icon(move |_, _| {
                                    render_icon(LucideIcon::Settings, px(13.0), muted)
                                        .into_any_element()
                                })
                                .on_click(move |window, cx| {
                                    let target_id = active_id.clone();
                                    edit_entity.update(cx, |shell, cx| {
                                        shell.open_edit_cluster_modal(&target_id, window, cx);
                                    });
                                }),
                        )
                        .item(
                            MenuItem::new("Disconnect")
                                .icon(move |_, _| {
                                    render_icon(LucideIcon::Unplug, px(13.0), muted)
                                        .into_any_element()
                                })
                                .on_click(move |_window, cx| {
                                    disconnect_entity.update(cx, |shell, cx| {
                                        shell.disconnect_cluster(cx);
                                    });
                                }),
                        );
                }

                if has_any_clusters {
                    menu = menu.separator();
                }

                let add_entity = entity.clone();
                let muted = orbit_theme.text.muted;
                menu.item(
                    MenuItem::new("Add Cluster…")
                        .icon(move |_, _| {
                            render_icon(LucideIcon::Plus, px(13.0), muted).into_any_element()
                        })
                        .on_click(move |window, cx| {
                            add_entity.update(cx, |shell, cx| {
                                shell.open_add_cluster_modal(window, cx);
                            });
                        }),
                )
            },
        )
        .into_any_element()
    }

    fn cluster_header_presentation(
        &self,
        theme: &OrbitTheme,
    ) -> (
        SharedString,
        SharedString,
        Rgba,
        Rgba,
        Option<LucideIcon>,
    ) {
        let on_solid = theme.text.on_accent;
        match &self.state.connection_state {
            ClusterConnectionState::Connected { display_name, .. } => {
                if self.is_active_cluster_safe_mode() {
                    let remaining = self.active_cluster_safe_mode_remaining();
                    let subtitle = crate::state::format_sidebar_safe_mode_subtitle(remaining);
                    let (bg, icon) = if remaining.is_some() {
                        (theme.semantic.warning.solid, LucideIcon::LockOpen)
                    } else {
                        (theme.semantic.danger.solid, LucideIcon::ShieldAlert)
                    };
                    (
                        SharedString::from(display_name.clone()),
                        SharedString::from(subtitle),
                        bg,
                        on_solid,
                        Some(icon),
                    )
                } else {
                    (
                        SharedString::from(display_name.clone()),
                        SharedString::from("Connected"),
                        theme.semantic.success.solid,
                        on_solid,
                        None,
                    )
                }
            }
            ClusterConnectionState::Connecting { display_name, .. } => (
                SharedString::from(display_name.clone()),
                SharedString::from("Connecting…"),
                theme.semantic.warning.solid,
                on_solid,
                None,
            ),
            ClusterConnectionState::Unreachable { display_name, .. } => (
                SharedString::from(display_name.clone()),
                SharedString::from("Unreachable"),
                theme.semantic.danger.solid,
                on_solid,
                None,
            ),
            ClusterConnectionState::Error { display_name, .. } => (
                SharedString::from(
                    display_name
                        .clone()
                        .unwrap_or_else(|| "Select Cluster".to_string()),
                ),
                SharedString::from("Error"),
                theme.semantic.danger.solid,
                on_solid,
                None,
            ),
            ClusterConnectionState::Disconnected => {
                let label = self
                    .state
                    .active_cluster_id
                    .as_deref()
                    .and_then(|id| self.state.clusters.iter().find(|c| c.id == id))
                    .map(cluster_display_label)
                    .unwrap_or_else(|| "Select Cluster".to_string());
                (
                    SharedString::from(label),
                    SharedString::from("Disconnected"),
                    theme.surface.control_bg,
                    theme.text.secondary,
                    None,
                )
            }
        }
    }

    fn render_resources_sidebar_group(
        &self,
        is_collapsed: bool,
        is_connected: bool,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut group = div().w_full().flex().flex_col().gap_0p5();
        if !is_collapsed {
            group = group.child(
                apply_text_step(div(), theme.typography.size_3xs)
                    .px_2()
                    .py_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text.muted)
                    .child("Resources"),
            );
        }

        let nav_sel = theme.nav_selection();
        let hover_bg = theme.surface.bg_hover;

        for category in SidebarCategory::ALL.iter().copied() {
            if category == SidebarCategory::Clusters {
                continue;
            }
            let is_category_active = self.sidebar.active_category == category;
            let default_open =
                matches!(category, SidebarCategory::Core | SidebarCategory::Workloads)
                    || is_category_active;
            let group_key = format!("cat:{}", category.id());
            let is_open = !is_collapsed && self.sidebar.is_group_open(&group_key, default_open);
            let active_collapsed = is_collapsed && is_category_active;
            let key_for_click = group_key.clone();

            let header = div()
                .id(SharedString::from(format!("sidebar-cat-{}", category.id())))
                .w_full()
                .h(px(30.0))
                .px_2()
                .rounded(theme.style.radius_control)
                .flex()
                .items_center()
                .when(is_collapsed, |el| el.justify_center())
                .when(!is_collapsed, |el| el.justify_between())
                .gap_2()
                .cursor_pointer()
                .when(active_collapsed, |el| el.bg(nav_sel.active_bg))
                .hover(move |s| s.bg(hover_bg))
                .on_click(cx.listener(move |this, _event, _window, cx| {
                    if this.sidebar.is_collapsed {
                        this.sidebar.toggle_collapse();
                        if let Some(default_view) = category.default_view() {
                            this.select_workspace_view(default_view, cx);
                        } else {
                            cx.notify();
                        }
                    } else {
                        this.sidebar.toggle_group(&key_for_click, default_open);
                        cx.notify();
                    }
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .min_w_0()
                        .child(render_icon(
                            category.icon(),
                            px(15.0),
                            if active_collapsed {
                                nav_sel.active_fg
                            } else {
                                theme.text.secondary
                            },
                        ))
                        .when(!is_collapsed, |el| {
                            el.child(
                                apply_text_step(div(), theme.typography.size_xs)
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.text.primary)
                                    .truncate()
                                    .child(category.label()),
                            )
                        }),
                )
                .when(!is_collapsed, |el| {
                    el.child(render_icon(
                        if is_open {
                            LucideIcon::ChevronDown
                        } else {
                            LucideIcon::ChevronRight
                        },
                        px(12.0),
                        theme.text.muted,
                    ))
                });

            group = group.child(header);

            if is_open {
                let mut sub = div().w_full().pl_3().flex().flex_col().gap_0p5();
                for &view in category.nav_items() {
                    sub = sub.child(self.render_resource_sub_item(view, is_connected, theme, cx));
                }
                group = group.child(sub);
            }
        }

        group.into_any_element()
    }

    fn render_custom_resources_sidebar_group(
        &self,
        is_collapsed: bool,
        is_connected: bool,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut group = div().w_full().flex().flex_col().gap_0p5();
        if !is_collapsed {
            group = group.child(
                apply_text_step(div(), theme.typography.size_3xs)
                    .px_2()
                    .py_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text.muted)
                    .child("Custom Resources"),
            );
        }

        let nav_sel = theme.nav_selection();
        let hover_bg = theme.surface.bg_hover;
        let active_tab = self.tabs.active_tab();
        let defs_active = matches!(
            active_tab.as_ref(),
            Some(crate::navigation::WorkspaceTab::View(
                WorkspaceView::CustomResourceDefinitions
            ))
        );
        let crd_count = if self.resources.crds.status == crate::state::CrdsLoadStatus::Loaded {
            Some(self.resources.crds.crds.len())
        } else {
            None
        };

        group = group.child(
            div()
                .id("sidebar-crd-definitions")
                .w_full()
                .h(px(28.0))
                .px_2()
                .rounded(theme.style.radius_control)
                .flex()
                .items_center()
                .when(is_collapsed, |el| el.justify_center())
                .when(!is_collapsed, |el| el.justify_between())
                .gap_2()
                .cursor_pointer()
                .when(defs_active, |el| el.bg(nav_sel.active_bg))
                .when(!defs_active, |el| el.hover(move |s| s.bg(hover_bg)))
                .on_click(cx.listener(|this, _event, _window, cx| {
                    if this.sidebar.is_collapsed {
                        this.sidebar.toggle_collapse();
                    }
                    this.select_workspace_view(WorkspaceView::CustomResourceDefinitions, cx);
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .min_w_0()
                        .child(render_icon(
                            LucideIcon::Blocks,
                            px(14.0),
                            if defs_active {
                                nav_sel.active_fg
                            } else {
                                theme.text.secondary
                            },
                        ))
                        .when(!is_collapsed, |el| {
                            el.child(
                                apply_text_step(div(), theme.typography.size_xs)
                                    .text_color(if defs_active {
                                        nav_sel.active_fg
                                    } else {
                                        theme.text.primary
                                    })
                                    .truncate()
                                    .child("Definitions"),
                            )
                        }),
                )
                .when(!is_collapsed && crd_count.is_some(), |el| {
                    el.child(
                        apply_text_step(div(), theme.typography.size_2xs)
                            .text_color(theme.text.muted)
                            .child(crd_count.unwrap_or(0).to_string()),
                    )
                }),
        );

        if !is_collapsed && is_connected {
            match self.resources.crds.status {
                crate::state::CrdsLoadStatus::Loading => {
                    group = group.child(render_sidebar_info_row(
                        LucideIcon::LoaderCircle,
                        "Discovering CRDs...",
                        theme,
                    ));
                }
                crate::state::CrdsLoadStatus::Forbidden => {
                    group = group.child(render_sidebar_info_row(
                        LucideIcon::ShieldAlert,
                        "CRD access restricted",
                        theme,
                    ));
                }
                crate::state::CrdsLoadStatus::Error => {
                    group = group.child(
                        div()
                            .id("sidebar-crd-retry")
                            .w_full()
                            .h(px(28.0))
                            .px_2()
                            .rounded(theme.style.radius_control)
                            .flex()
                            .items_center()
                            .gap_2()
                            .cursor_pointer()
                            .hover(move |s| s.bg(hover_bg))
                            .on_click(cx.listener(|this, _event, _window, cx| {
                                if let Some(cid) = this.active_cluster_id().map(str::to_string) {
                                    let cmd =
                                        this.resources.crds.begin_load_for_cluster(&cid, true);
                                    this.dispatch_command(cmd);
                                    cx.notify();
                                }
                            }))
                            .child(render_icon(
                                LucideIcon::TriangleAlert,
                                px(14.0),
                                theme.semantic.warning.solid,
                            ))
                            .child(
                                apply_text_step(div(), theme.typography.size_xs)
                                    .text_color(theme.text.secondary)
                                    .child("Failed to load CRDs"),
                            ),
                    );
                }
                crate::state::CrdsLoadStatus::Idle => {}
                crate::state::CrdsLoadStatus::Loaded => {
                    if self.resources.crds.crds.is_empty() {
                        group = group.child(
                            apply_text_step(div(), theme.typography.size_xs)
                                .px_2()
                                .py_1()
                                .text_color(theme.text.muted)
                                .child("No CRDs found"),
                        );
                    } else {
                        let filter_input = self.crd_sidebar_filter_input.clone();
                        group = group.child(
                            div()
                                .w_full()
                                .px_1()
                                .py_1()
                                .child(Input::new("crd-sidebar-filter-input", &filter_input).xsmall()),
                        );
                        let is_filtering = !self.resources.crds.sidebar_filter.trim().is_empty();
                        let groups = self.resources.crds.grouped_crds();
                        if groups.is_empty() {
                            group = group.child(
                                apply_text_step(div(), theme.typography.size_xs)
                                    .px_2()
                                    .py_1()
                                    .text_color(theme.text.muted)
                                    .child("No matching CRDs"),
                            );
                        } else {
                            for (group_name, crds) in groups {
                                let is_group_active = matches!(
                                    active_tab.as_ref(),
                                    Some(crate::navigation::WorkspaceTab::CustomResource(t))
                                        if t.spec.group == group_name
                                            || (group_name == "core" && t.spec.group.is_empty())
                                );
                                let default_open = is_filtering || is_group_active;
                                let crd_key = format!("crd:{group_name}");
                                let is_open = self.sidebar.is_group_open(&crd_key, default_open);
                                let key_for_click = crd_key.clone();

                                group = group.child(
                                    div()
                                        .id(SharedString::from(format!("sidebar-crd-grp-{group_name}")))
                                        .w_full()
                                        .h(px(26.0))
                                        .px_2()
                                        .rounded(theme.style.radius_control)
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(hover_bg))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.sidebar.toggle_group(&key_for_click, default_open);
                                            cx.notify();
                                        }))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_2()
                                                .min_w_0()
                                                .child(render_icon(
                                                    LucideIcon::Folder,
                                                    px(13.0),
                                                    theme.text.muted,
                                                ))
                                                .child(
                                                    apply_text_step(div(), theme.typography.size_xs)
                                                        .text_color(theme.text.secondary)
                                                        .truncate()
                                                        .child(group_name.clone()),
                                                ),
                                        )
                                        .child(render_icon(
                                            if is_open {
                                                LucideIcon::ChevronDown
                                            } else {
                                                LucideIcon::ChevronRight
                                            },
                                            px(11.0),
                                            theme.text.muted,
                                        )),
                                );

                                if is_open {
                                    let mut sub = div().w_full().pl_4().flex().flex_col().gap_0p5();
                                    for crd in crds {
                                        let spec = crd.to_dynamic_spec();
                                        let is_item_active = matches!(
                                            active_tab.as_ref(),
                                            Some(crate::navigation::WorkspaceTab::CustomResource(t))
                                                if t.spec == spec
                                        );
                                        let crd_clone = crd.clone();
                                        sub = sub.child(
                                            div()
                                                .id(SharedString::from(format!(
                                                    "sidebar-crd-item-{}-{}",
                                                    crd.group, crd.plural
                                                )))
                                                .w_full()
                                                .h(px(26.0))
                                                .px_2()
                                                .rounded(theme.style.radius_control)
                                                .flex()
                                                .items_center()
                                                .cursor_pointer()
                                                .when(is_item_active, |el| el.bg(nav_sel.active_bg))
                                                .when(!is_item_active, |el| {
                                                    el.hover(move |s| s.bg(hover_bg))
                                                })
                                                .on_click(cx.listener(
                                                    move |this, _event, _window, cx| {
                                                        this.open_custom_resource_tab(
                                                            &crd_clone, cx,
                                                        );
                                                    },
                                                ))
                                                .child(
                                                    apply_text_step(div(), theme.typography.size_xs)
                                                        .text_color(if is_item_active {
                                                            nav_sel.active_fg
                                                        } else {
                                                            theme.text.secondary
                                                        })
                                                        .truncate()
                                                        .child(crd.kind.clone()),
                                                ),
                                        );
                                    }
                                    group = group.child(sub);
                                }
                            }
                        }
                    }
                }
            }
        }

        group.into_any_element()
    }

    fn render_resource_sub_item(
        &self,
        view: WorkspaceView,
        is_connected: bool,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_active = self.sidebar.active_view == view;
        let badge_count = self.resources.sidebar_badge_count(view, is_connected);
        let nav_sel = theme.nav_selection();
        let hover_bg = theme.surface.bg_hover;

        div()
            .id(SharedString::from(format!("sidebar-view-{}", view.id())))
            .w_full()
            .h(px(28.0))
            .px_2()
            .rounded(theme.style.radius_control)
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .cursor_pointer()
            .when(is_active, |el| el.bg(nav_sel.active_bg))
            .when(!is_active, |el| el.hover(move |s| s.bg(hover_bg)))
            .on_click(cx.listener(move |this, _event, _window, cx| {
                this.select_workspace_view(view, cx);
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .min_w_0()
                    .child(render_icon(
                        view.icon(),
                        px(14.0),
                        if is_active {
                            nav_sel.active_fg
                        } else {
                            theme.text.muted
                        },
                    ))
                    .child(
                        apply_text_step(div(), theme.typography.size_xs)
                            .font_weight(if is_active {
                                FontWeight::MEDIUM
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if is_active {
                                nav_sel.active_fg
                            } else {
                                theme.text.secondary
                            })
                            .truncate()
                            .child(view.label()),
                    ),
            )
            .when_some(badge_count, |el, count| {
                el.child(
                    apply_text_step(div(), theme.typography.size_2xs)
                        .text_color(theme.text.muted)
                        .flex_shrink_0()
                        .child(count.to_string()),
                )
            })
            .into_any_element()
    }

    fn render_sidebar_footer(
        &self,
        is_collapsed: bool,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let unread = self.notifications.unread_count();
        let notifications_label = if unread > 0 {
            format!("Notifications ({unread})")
        } else {
            "Notifications".to_string()
        };
        let profile_label = self
            .state
            .active_profile
            .as_ref()
            .and_then(|p| p.user_name.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("User Profile")
            .to_string();

        let avatar_icon: AnyElement = div()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .child(render_icon(
                LucideIcon::CircleUser,
                px(16.0),
                theme.text.secondary,
            ))
            .when(unread > 0, |el| {
                el.child(
                    div()
                        .absolute()
                        .top(px(-2.0))
                        .right(px(-2.0))
                        .size(px(6.0))
                        .rounded_full()
                        .bg(theme.semantic.danger.solid),
                )
            })
            .into_any_element();

        let entity = cx.entity().clone();
        let hover_bg = theme.surface.bg_hover;
        let mut footer = div()
            .w_full()
            .px_2()
            .py_1p5()
            .rounded(theme.style.radius_control)
            .flex()
            .items_center()
            .cursor_pointer()
            .hover(move |s| s.bg(hover_bg));

        if is_collapsed {
            footer = footer.justify_center().child(avatar_icon);
        } else {
            footer = footer
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .flex_1()
                        .min_w_0()
                        .child(avatar_icon)
                        .child(
                            div()
                                .text_sm()
                                .text_color(theme.text.primary)
                                .truncate()
                                .child(profile_label),
                        ),
                )
                .child(render_icon(
                    LucideIcon::ChevronsUpDown,
                    px(14.0),
                    theme.text.muted,
                ));
        }

        DropdownMenu::new(
            "sidebar-profile-footer-menu",
            footer,
            move |mut menu, _window, cx| {
                let orbit_theme = OrbitTheme::get(cx).clone();
                let muted = orbit_theme.text.muted;
                let profile_entity = entity.clone();
                let notifications_entity = entity.clone();
                let settings_entity = entity.clone();

                menu = menu
                    .item(
                        MenuItem::new("User Profile")
                            .icon(move |_, _| {
                                render_icon(LucideIcon::CircleUser, px(13.0), muted)
                                    .into_any_element()
                            })
                            .on_click(move |_window, cx| {
                                profile_entity.update(cx, |shell, cx| {
                                    shell.toggle_shell_drawer(ActiveShellDrawer::UserProfile, cx);
                                });
                            }),
                    )
                    .item(
                        MenuItem::new(SharedString::from(notifications_label.clone()))
                            .icon(move |_, _| {
                                render_icon(LucideIcon::Bell, px(13.0), muted).into_any_element()
                            })
                            .on_click(move |_window, cx| {
                                notifications_entity.update(cx, |shell, cx| {
                                    shell.toggle_shell_drawer(
                                        ActiveShellDrawer::Notifications,
                                        cx,
                                    );
                                });
                            }),
                    )
                    .separator();

                if ORBIT_SHELL_CHROME.show_activity_settings_btn {
                    menu = menu.item(
                        MenuItem::new("Settings")
                            .icon(move |_, _| {
                                render_icon(LucideIcon::Settings, px(13.0), muted)
                                    .into_any_element()
                            })
                            .on_click(move |window, cx| {
                                settings_entity.update(cx, |shell, cx| {
                                    shell.open_settings_dialog(window, cx);
                                });
                            }),
                    );
                }

                menu.separator().item(
                    MenuItem::new("GitHub Repository")
                        .icon(move |_, _| {
                            render_icon(LucideIcon::GitBranch, px(13.0), muted).into_any_element()
                        })
                        .on_click(|_window, cx| {
                            cx.open_url(ORBIT_GITHUB_REPO_URL);
                        }),
                )
            },
        )
        .anchor(Anchor::BottomLeft)
        .into_any_element()
    }
}

fn render_sidebar_info_row(icon: LucideIcon, label: &'static str, theme: &OrbitTheme) -> AnyElement {
    div()
        .w_full()
        .h(px(26.0))
        .px_2()
        .flex()
        .items_center()
        .gap_2()
        .child(render_icon(icon, px(13.0), theme.text.muted))
        .child(
            apply_text_step(div(), theme.typography.size_xs)
                .text_color(theme.text.muted)
                .truncate()
                .child(label),
        )
        .into_any_element()
}
