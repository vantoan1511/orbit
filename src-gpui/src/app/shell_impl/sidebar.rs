use gpui::{
    Anchor, AnyElement, Context, CursorStyle, FontWeight, MouseButton, SharedString,
    assets::IconName,
    component::{
        ActiveTheme as _, Icon, Side,
        badge::Badge,
        h_flex,
        menu::{DropdownMenu as _, PopupMenuItem},
        sidebar::{
            Sidebar, SidebarCollapsible, SidebarFooter, SidebarGroup, SidebarHeader, SidebarMenu,
            SidebarMenuItem, SidebarToggleButton,
        },
        v_flex,
    },
    div,
    prelude::*,
    px, relative,
};

use super::super::*;
use crate::components::ActiveShellDrawer;
use crate::icons::{theme_mode_kit_icon, theme_mode_tooltip};
use crate::navigation::{SidebarCategory, WorkspaceView};
use crate::state::ClusterConnectionState;
use crate::theme::OrbitTheme;

impl OrbitShell {
    pub(crate) fn render_workspace_sidebar(&self, cx: &mut Context<Self>) -> AnyElement {
        let is_collapsed = self.sidebar.is_collapsed;
        let is_connected = matches!(
            self.state.connection_state,
            ClusterConnectionState::Connected { .. }
        );

        let header = self.render_sidebar_header(is_collapsed, cx);
        let resources_group = self.render_resources_sidebar_group(is_collapsed, is_connected, cx);
        let footer = self.render_sidebar_footer(is_collapsed, cx);

        let sidebar = Sidebar::<SidebarGroup<SidebarMenu>>::new("orbit-workspace-sidebar")
            .side(Side::Left)
            .collapsible(SidebarCollapsible::Icon)
            .collapsed(is_collapsed)
            .w(px(self.sidebar.panel_width))
            .header(header)
            .child(resources_group)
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

    fn render_sidebar_header(&self, is_collapsed: bool, cx: &mut Context<Self>) -> AnyElement {
        let toggle_btn = SidebarToggleButton::new()
            .collapsed(is_collapsed)
            .accessibility_label("Toggle sidebar")
            .on_click(cx.listener(|this, _event, _window, cx| {
                this.sidebar.toggle_collapse();
                cx.notify();
            }));

        if is_collapsed {
            return h_flex()
                .w_full()
                .items_center()
                .justify_center()
                .child(toggle_btn)
                .into_any_element();
        }

        h_flex()
            .w_full()
            .items_center()
            .gap_1()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(self.render_cluster_dropdown_header(cx)),
            )
            .child(toggle_btn)
            .into_any_element()
    }

    fn render_cluster_dropdown_header(&self, cx: &mut Context<Self>) -> AnyElement {
        let (active_label, status_label, badge_bg, badge_fg) = self.cluster_header_presentation(cx);
        let clusters: Vec<(String, String, bool)> = self
            .state
            .clusters
            .iter()
            .map(|c| {
                let is_active = self.state.active_cluster_id.as_deref() == Some(c.id.as_str());
                (c.id.clone(), cluster_display_label(c), is_active)
            })
            .collect();
        let has_active_cluster = self.state.active_cluster_id.is_some();
        let can_reconnect = has_active_cluster
            && !matches!(
                self.state.connection_state,
                ClusterConnectionState::Connecting { .. }
            );
        let entity = cx.entity().clone();

        SidebarHeader::new()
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
                    .child(Icon::new(IconName::Server).size_4()),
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
            )
            .dropdown_menu(move |mut menu, _window, _cx| {
                for (id, label, is_active) in &clusters {
                    let select_entity = entity.clone();
                    let cluster_id = id.clone();
                    let icon = if *is_active {
                        IconName::Check
                    } else {
                        IconName::Server
                    };
                    menu = menu.item(
                        PopupMenuItem::new(SharedString::from(label.clone()))
                            .icon(icon)
                            .on_click(move |_, _window, cx| {
                                select_entity.update(cx, |shell, cx| {
                                    shell.select_cluster(&cluster_id, cx);
                                });
                            }),
                    );
                }

                if has_active_cluster {
                    let reconnect_entity = entity.clone();
                    let disconnect_entity = entity.clone();
                    menu = menu
                        .separator()
                        .item(
                            PopupMenuItem::new("Reconnect")
                                .icon(IconName::RefreshCw)
                                .disabled(!can_reconnect)
                                .on_click(move |_, _window, cx| {
                                    reconnect_entity.update(cx, |shell, cx| {
                                        shell.reconnect_cluster(cx);
                                    });
                                }),
                        )
                        .item(
                            PopupMenuItem::new("Disconnect")
                                .icon(IconName::Unplug)
                                .on_click(move |_, _window, cx| {
                                    disconnect_entity.update(cx, |shell, cx| {
                                        shell.disconnect_cluster(cx);
                                    });
                                }),
                        );
                }

                if !clusters.is_empty() {
                    menu = menu.separator();
                }

                let add_entity = entity.clone();
                menu.item(
                    PopupMenuItem::new("Add Cluster…")
                        .icon(IconName::Plus)
                        .on_click(move |_, window, cx| {
                            add_entity.update(cx, |shell, cx| {
                                shell.open_add_cluster_modal(window, cx);
                            });
                        }),
                )
            })
            .into_any_element()
    }

    fn cluster_header_presentation(
        &self,
        cx: &Context<Self>,
    ) -> (SharedString, SharedString, gpui::Hsla, gpui::Hsla) {
        let theme = cx.theme();
        match &self.state.connection_state {
            ClusterConnectionState::Connected { display_name, .. } => (
                SharedString::from(display_name.clone()),
                SharedString::from("Connected"),
                theme.success,
                theme.success_foreground,
            ),
            ClusterConnectionState::Connecting { display_name, .. } => (
                SharedString::from(display_name.clone()),
                SharedString::from("Connecting…"),
                theme.warning,
                theme.warning_foreground,
            ),
            ClusterConnectionState::Unreachable { display_name, .. } => (
                SharedString::from(display_name.clone()),
                SharedString::from("Unreachable"),
                theme.danger,
                theme.danger_foreground,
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
        let is_settings = self.sidebar.active_view == WorkspaceView::Settings;

        for category in SidebarCategory::ALL.iter().copied() {
            if category == SidebarCategory::Clusters {
                continue;
            }
            let is_category_active = !is_settings && self.sidebar.active_category == category;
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
        let orbit_theme = OrbitTheme::get(cx).clone();
        let unread = self.notifications.unread_count();
        let theme_label = theme_mode_tooltip(orbit_theme.mode, orbit_theme.is_dark);
        let theme_icon = theme_mode_kit_icon(orbit_theme.mode);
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

        footer
            .dropdown_menu_with_anchor(Anchor::BottomLeft, move |mut menu, _window, _cx| {
                let profile_entity = entity.clone();
                let notifications_entity = entity.clone();
                let settings_entity = entity.clone();
                let theme_entity = entity.clone();

                menu = menu
                    .item(
                        PopupMenuItem::new("User Profile")
                            .icon(IconName::CircleUser)
                            .on_click(move |_, _window, cx| {
                                profile_entity.update(cx, |shell, cx| {
                                    shell
                                        .active_shell_drawer
                                        .toggle(ActiveShellDrawer::UserProfile);
                                    cx.notify();
                                });
                            }),
                    )
                    .item(
                        PopupMenuItem::new(SharedString::from(notifications_label.clone()))
                            .icon(IconName::Bell)
                            .on_click(move |_, _window, cx| {
                                notifications_entity.update(cx, |shell, cx| {
                                    shell
                                        .active_shell_drawer
                                        .toggle(ActiveShellDrawer::Notifications);
                                    cx.notify();
                                });
                            }),
                    )
                    .separator();

                if ORBIT_SHELL_CHROME.show_activity_settings_btn {
                    menu = menu.item(
                        PopupMenuItem::new("Settings")
                            .icon(IconName::Settings)
                            .on_click(move |_, _window, cx| {
                                settings_entity.update(cx, |shell, cx| {
                                    shell.select_workspace_view(WorkspaceView::Settings, cx);
                                });
                            }),
                    );
                }

                menu.item(
                    PopupMenuItem::new(SharedString::from(theme_label.clone()))
                        .icon(theme_icon)
                        .on_click(move |_, window, cx| {
                            theme_entity.update(cx, |shell, cx| {
                                let next_mode = OrbitTheme::get(cx).mode.next();
                                shell.select_theme_mode(next_mode, window, cx);
                            });
                        }),
                )
                .separator()
                .item(
                    PopupMenuItem::new("GitHub Repository")
                        .icon(IconName::GitBranch)
                        .on_click(|_, _window, cx| {
                            cx.open_url(ORBIT_GITHUB_REPO_URL);
                        }),
                )
            })
            .into_any_element()
    }
}
