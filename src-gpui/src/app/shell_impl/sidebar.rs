use gpui::{
    Anchor, AnyElement, Context, CursorStyle, FontWeight, MouseButton, SharedString,
    assets::IconName,
    component::{
        ActiveTheme as _, Icon, Side,
        badge::Badge,
        h_flex,
        sidebar::{
            Sidebar, SidebarCollapsible, SidebarFooter, SidebarGroup, SidebarHeader, SidebarMenu,
            SidebarMenuItem,
        },
        v_flex,
    },
    div,
    prelude::*,
    px, relative,
};
use lucide_icons::Icon as LucideIcon;
use orbit_ui::{DropdownMenu, Input, MenuItem};

use super::super::*;
use crate::components::ActiveShellDrawer;
use crate::icons::render_icon;
use crate::navigation::{SidebarCategory, WorkspaceView};
use crate::state::ClusterConnectionState;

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
        let is_collapsed = self.sidebar.is_collapsed;
        let is_connected = matches!(
            self.state.connection_state,
            ClusterConnectionState::Connected { .. }
        );

        let resources_group = self.render_resources_sidebar_group(is_collapsed, is_connected, cx);
        let custom_resources_group =
            self.render_custom_resources_sidebar_group(is_collapsed, is_connected, cx);
        let footer = self.render_sidebar_footer(is_collapsed, cx);

        let sidebar = Sidebar::<SidebarGroup<SidebarMenu>>::new("orbit-workspace-sidebar")
            .side(Side::Left)
            .collapsible(SidebarCollapsible::Icon)
            .collapsed(is_collapsed)
            .w(px(self.sidebar.panel_width))
            .when(!is_collapsed, |s| {
                s.header(self.render_cluster_dropdown_header(cx))
            })
            .child(resources_group)
            .when(is_connected, |s| s.child(custom_resources_group))
            .footer(footer);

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

    fn render_cluster_dropdown_header(&self, cx: &mut Context<Self>) -> AnyElement {
        let (active_label, status_label, badge_bg, badge_fg, badge_icon) =
            self.cluster_header_presentation(cx);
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

        let header = SidebarHeader::new()
            .w_full()
            .items_center()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size_8()
                    .rounded(cx.theme().radius)
                    .flex_shrink_0()
                    .bg(badge_bg)
                    .text_color(badge_fg)
                    .child(match badge_icon {
                        Some(icon) => crate::icons::render_icon(icon, px(16.0), badge_fg.into())
                            .into_any_element(),
                        None => Icon::new(IconName::Server).size_4().into_any_element(),
                    }),
            )
            .child(
                v_flex()
                    .gap_0()
                    .flex_1()
                    .min_w_0()
                    .line_height(relative(1.25))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(cx.theme().sidebar_foreground)
                            .truncate()
                            .child(active_label),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .truncate()
                            .child(status_label),
                    ),
            )
            .child(
                Icon::new(IconName::ChevronsUpDown)
                    .size_4()
                    .text_color(cx.theme().muted_foreground),
            );

        DropdownMenu::new(
            "sidebar-cluster-switcher-menu",
            header,
            move |mut menu, _window, cx| {
                let orbit_theme = crate::theme::OrbitTheme::get(cx).clone();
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
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        h_flex()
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
        cx: &Context<Self>,
    ) -> (
        SharedString,
        SharedString,
        gpui::Hsla,
        gpui::Hsla,
        Option<lucide_icons::Icon>,
    ) {
        let theme = cx.theme();
        match &self.state.connection_state {
            ClusterConnectionState::Connected { display_name, .. } => {
                if self.is_active_cluster_safe_mode() {
                    let remaining = self.active_cluster_safe_mode_remaining();
                    let subtitle = crate::state::format_sidebar_safe_mode_subtitle(remaining);
                    let (bg, fg, icon) = if remaining.is_some() {
                        (
                            theme.warning,
                            theme.warning_foreground,
                            lucide_icons::Icon::LockOpen,
                        )
                    } else {
                        (
                            theme.danger,
                            theme.danger_foreground,
                            lucide_icons::Icon::ShieldAlert,
                        )
                    };
                    (
                        SharedString::from(display_name.clone()),
                        SharedString::from(subtitle),
                        bg,
                        fg,
                        Some(icon),
                    )
                } else {
                    (
                        SharedString::from(display_name.clone()),
                        SharedString::from("Connected"),
                        theme.success,
                        theme.success_foreground,
                        None,
                    )
                }
            }
            ClusterConnectionState::Connecting { display_name, .. } => (
                SharedString::from(display_name.clone()),
                SharedString::from("Connecting…"),
                theme.warning,
                theme.warning_foreground,
                None,
            ),
            ClusterConnectionState::Unreachable { display_name, .. } => (
                SharedString::from(display_name.clone()),
                SharedString::from("Unreachable"),
                theme.danger,
                theme.danger_foreground,
                None,
            ),
            ClusterConnectionState::Error { display_name, .. } => (
                SharedString::from(
                    display_name
                        .clone()
                        .unwrap_or_else(|| "Select Cluster".to_string()),
                ),
                SharedString::from("Error"),
                theme.danger,
                theme.danger_foreground,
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
                    theme.secondary,
                    theme.secondary_foreground,
                    None,
                )
            }
        }
    }

    fn render_resources_sidebar_group(
        &self,
        is_collapsed: bool,
        is_connected: bool,
        cx: &mut Context<Self>,
    ) -> SidebarGroup<SidebarMenu> {
        let mut menu = SidebarMenu::new();

        for category in SidebarCategory::ALL.iter().copied() {
            if category == SidebarCategory::Clusters {
                continue;
            }
            let is_category_active = self.sidebar.active_category == category;
            let default_open =
                matches!(category, SidebarCategory::Core | SidebarCategory::Workloads)
                    || is_category_active;

            let sub_items: Vec<SidebarMenuItem> = category
                .nav_items()
                .iter()
                .copied()
                .map(|view| self.render_resource_sub_item(view, is_connected, cx))
                .collect();

            menu = menu.child(
                SidebarMenuItem::new(category.label())
                    .icon(category.kit_icon())
                    .active(is_collapsed && is_category_active)
                    .default_open(default_open)
                    .click_to_toggle(true)
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        if this.sidebar.is_collapsed {
                            this.sidebar.toggle_collapse();
                            if let Some(default_view) = category.default_view() {
                                this.select_workspace_view(default_view, cx);
                            } else {
                                cx.notify();
                            }
                        }
                    }))
                    .children(sub_items),
            );
        }

        SidebarGroup::new("Resources").child(menu)
    }

    fn render_custom_resources_sidebar_group(
        &self,
        is_collapsed: bool,
        is_connected: bool,
        cx: &mut Context<Self>,
    ) -> SidebarGroup<SidebarMenu> {
        let mut menu = SidebarMenu::new();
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

        let mut defs_item = SidebarMenuItem::new("Definitions")
            .icon(IconName::Blocks)
            .active(defs_active)
            .on_click(cx.listener(|this, _event, _window, cx| {
                if this.sidebar.is_collapsed {
                    this.sidebar.toggle_collapse();
                }
                this.select_workspace_view(WorkspaceView::CustomResourceDefinitions, cx);
            }));

        if let Some(count) = crd_count {
            defs_item = defs_item.suffix(move |_window, cx| {
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(count.to_string())
            });
        }
        menu = menu.child(defs_item);

        if !is_collapsed && is_connected {
            match self.resources.crds.status {
                crate::state::CrdsLoadStatus::Loading => {
                    menu = menu.child(
                        SidebarMenuItem::new("Discovering CRDs...")
                            .icon(IconName::LoaderCircle)
                            .disable(true),
                    );
                }
                crate::state::CrdsLoadStatus::Forbidden => {
                    menu = menu.child(
                        SidebarMenuItem::new("CRD access restricted")
                            .icon(IconName::ShieldAlert)
                            .disable(true),
                    );
                }
                crate::state::CrdsLoadStatus::Error => {
                    menu = menu.child(
                        SidebarMenuItem::new("Failed to load CRDs")
                            .icon(IconName::TriangleAlert)
                            .on_click(cx.listener(|this, _event, _window, cx| {
                                if let Some(cid) = this.active_cluster_id().map(str::to_string) {
                                    let cmd = this.resources.crds.begin_load_for_cluster(&cid, true);
                                    this.dispatch_command(cmd);
                                    cx.notify();
                                }
                            })),
                    );
                }
                crate::state::CrdsLoadStatus::Idle => {}
                crate::state::CrdsLoadStatus::Loaded => {
                    if self.resources.crds.crds.is_empty() {
                        menu = menu.child(
                            SidebarMenuItem::new("No CRDs found")
                                .disable(true),
                        );
                    } else {
                        let filter_input = self.crd_sidebar_filter_input.clone();
                        menu = menu.child(
                            SidebarMenuItem::new("")
                                .disable(true)
                                .suffix(move |_window, _cx| {
                                    div().w_full().child(
                                        Input::new("crd-sidebar-filter-input", &filter_input)
                                            .xsmall(),
                                    )
                                }),
                        );
                        let is_filtering = !self.resources.crds.sidebar_filter.trim().is_empty();
                        let groups = self.resources.crds.grouped_crds();
                        if groups.is_empty() {
                            menu = menu.child(
                                SidebarMenuItem::new("No matching CRDs")
                                    .disable(true),
                            );
                        } else {
                            for (group_name, crds) in groups {
                                let is_group_active = matches!(
                                    active_tab.as_ref(),
                                    Some(crate::navigation::WorkspaceTab::CustomResource(t))
                                        if t.spec.group == group_name
                                            || (group_name == "core" && t.spec.group.is_empty())
                                );
                                let sub_items: Vec<SidebarMenuItem> = crds
                                    .into_iter()
                                    .map(|crd| {
                                        let spec = crd.to_dynamic_spec();
                                        let is_item_active = matches!(
                                            active_tab.as_ref(),
                                            Some(crate::navigation::WorkspaceTab::CustomResource(t))
                                                if t.spec == spec
                                        );
                                        let crd_clone = crd.clone();
                                        SidebarMenuItem::new(crd.kind.clone())
                                            .active(is_item_active)
                                            .on_click(cx.listener(move |this, _event, _window, cx| {
                                                this.open_custom_resource_tab(&crd_clone, cx);
                                            }))
                                    })
                                    .collect();

                                menu = menu.child(
                                    SidebarMenuItem::new(group_name)
                                        .icon(IconName::Folder)
                                        .default_open(is_filtering || is_group_active)
                                        .click_to_toggle(true)
                                        .children(sub_items),
                                );
                            }
                        }
                    }
                }
            }
        }

        SidebarGroup::new("Custom Resources").child(menu)
    }

    fn render_resource_sub_item(
        &self,
        view: WorkspaceView,
        is_connected: bool,
        cx: &mut Context<Self>,
    ) -> SidebarMenuItem {
        let is_active = self.sidebar.active_view == view;
        let badge_count = self.resources.sidebar_badge_count(view, is_connected);

        let mut item = SidebarMenuItem::new(view.label())
            .icon(view.kit_icon())
            .active(is_active)
            .on_click(cx.listener(move |this, _event, _window, cx| {
                this.select_workspace_view(view, cx);
            }));

        if let Some(count) = badge_count {
            item = item.suffix(move |_, cx| {
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(count.to_string())
            });
        }

        item
    }

    fn render_sidebar_footer(&self, is_collapsed: bool, cx: &mut Context<Self>) -> AnyElement {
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

        let avatar_icon: AnyElement = if unread > 0 {
            Badge::new()
                .dot()
                .child(Icon::new(IconName::CircleUser))
                .into_any_element()
        } else {
            Icon::new(IconName::CircleUser).into_any_element()
        };

        let entity = cx.entity().clone();
        let mut footer = SidebarFooter::new().items_center();

        if is_collapsed {
            footer = footer.justify_center().child(avatar_icon);
        } else {
            footer = footer
                .justify_between()
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .flex_1()
                        .min_w_0()
                        .child(avatar_icon)
                        .child(
                            div()
                                .text_sm()
                                .text_color(cx.theme().sidebar_foreground)
                                .truncate()
                                .child(profile_label),
                        ),
                )
                .child(Icon::new(IconName::ChevronsUpDown).text_color(cx.theme().muted_foreground));
        }

        DropdownMenu::new(
            "sidebar-profile-footer-menu",
            footer,
            move |mut menu, _window, cx| {
                let orbit_theme = crate::theme::OrbitTheme::get(cx).clone();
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
