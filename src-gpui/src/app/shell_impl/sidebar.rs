use gpui::{
    AnyElement, Context, CursorStyle, FontWeight, MouseButton, SharedString,
    assets::IconName,
    component::{
        ActiveTheme as _, Selectable as _, Side, Sizable as _,
        badge::Badge,
        button::{Button, ButtonVariants as _},
        h_flex,
        menu::PopupMenuItem,
        sidebar::{
            Sidebar, SidebarCollapsible, SidebarFooter, SidebarGroup, SidebarHeader, SidebarMenu,
            SidebarMenuItem, SidebarToggleButton,
        },
        v_flex,
    },
    div,
    prelude::*,
    px,
};

use super::super::*;
use crate::components::{ActiveShellDrawer, notifications_tooltip};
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
        let groups = vec![
            self.render_clusters_sidebar_group(is_collapsed, cx),
            self.render_resources_sidebar_group(is_collapsed, is_connected, cx),
        ];
        let footer = self.render_sidebar_footer(is_collapsed, cx);

        let sidebar = Sidebar::<SidebarGroup<SidebarMenu>>::new("orbit-workspace-sidebar")
            .side(Side::Left)
            .collapsible(SidebarCollapsible::Icon)
            .collapsed(is_collapsed)
            .w(px(self.sidebar.panel_width))
            .header(header)
            .children(groups)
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

    fn render_sidebar_header(&self, is_collapsed: bool, cx: &mut Context<Self>) -> SidebarHeader {
        let mut header = SidebarHeader::new().items_center();

        if is_collapsed {
            header = header.justify_center().p_0();
        } else {
            header = header.justify_between().child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(cx.theme().sidebar_foreground)
                    .child("Orbit"),
            );
        }

        header.child(
            SidebarToggleButton::new()
                .collapsed(is_collapsed)
                .accessibility_label("Toggle sidebar")
                .on_click(cx.listener(|this, _event, _window, cx| {
                    this.sidebar.toggle_collapse();
                    cx.notify();
                })),
        )
    }

    fn render_clusters_sidebar_group(
        &self,
        is_collapsed: bool,
        cx: &mut Context<Self>,
    ) -> SidebarGroup<SidebarMenu> {
        let mut menu = SidebarMenu::new();

        if self.state.clusters.is_empty() {
            menu = menu.child(
                SidebarMenuItem::new("Add Cluster")
                    .icon(IconName::Plus)
                    .on_click(cx.listener(|this, _event, window, cx| {
                        this.open_add_cluster_modal(window, cx);
                    })),
            );
        } else {
            let orbit_theme = OrbitTheme::get(cx).clone();
            for cluster in &self.state.clusters {
                menu = menu.child(self.render_cluster_menu_item(cluster, &orbit_theme, cx));
            }
        }

        let mut group = SidebarGroup::new("Clusters").child(menu);
        if !is_collapsed {
            let entity = cx.entity().clone();
            group = group.suffix(move |_, _| {
                let entity = entity.clone();
                Button::new("sidebar-add-cluster-btn")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Plus)
                    .tooltip("Add Cluster")
                    .on_click(move |_, window, cx| {
                        entity.update(cx, |shell, cx| {
                            shell.open_add_cluster_modal(window, cx);
                        });
                    })
            });
        }
        group
    }

    fn render_cluster_menu_item(
        &self,
        cluster: &orbit_core::kubernetes::models::ClusterInfo,
        orbit_theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> SidebarMenuItem {
        let cluster_id = cluster.id.clone();
        let click_cluster_id = cluster_id.clone();
        let connect_cluster_id = cluster_id.clone();
        let is_active = self.state.active_cluster_id.as_deref() == Some(cluster_id.as_str());
        let can_reconnect = is_active
            && !matches!(
                self.state.connection_state,
                ClusterConnectionState::Connecting { .. }
            );
        let display = cluster_display_label(cluster);
        let dot_color = cluster_dot_color(cluster, orbit_theme);
        let entity_for_menu = cx.entity().clone();

        SidebarMenuItem::new(SharedString::from(display))
            .icon(IconName::Server)
            .active(is_active)
            .suffix(move |_, _| {
                div()
                    .w(px(7.0))
                    .h(px(7.0))
                    .rounded_full()
                    .flex_shrink_0()
                    .bg(dot_color)
            })
            .on_click(cx.listener(move |this, _event, _window, cx| {
                this.select_cluster(&click_cluster_id, cx);
            }))
            .context_menu(move |menu, _window, _cx| {
                if is_active {
                    let reconnect_entity = entity_for_menu.clone();
                    let disconnect_entity = entity_for_menu.clone();
                    menu.item(
                        PopupMenuItem::new("Reconnect")
                            .disabled(!can_reconnect)
                            .on_click(move |_, _window, cx| {
                                reconnect_entity.update(cx, |shell, cx| {
                                    shell.reconnect_cluster(cx);
                                });
                            }),
                    )
                    .item(
                        PopupMenuItem::new("Disconnect").on_click(move |_, _window, cx| {
                            disconnect_entity.update(cx, |shell, cx| {
                                shell.disconnect_cluster(cx);
                            });
                        }),
                    )
                } else {
                    let connect_entity = entity_for_menu.clone();
                    let connect_id = connect_cluster_id.clone();
                    menu.item(
                        PopupMenuItem::new("Connect").on_click(move |_, _window, cx| {
                            connect_entity.update(cx, |shell, cx| {
                                shell.select_cluster(&connect_id, cx);
                            });
                        }),
                    )
                }
            })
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

    fn render_sidebar_footer(&self, is_collapsed: bool, cx: &mut Context<Self>) -> SidebarFooter {
        let orbit_theme = OrbitTheme::get(cx).clone();
        let is_settings = self.sidebar.active_view == WorkspaceView::Settings;
        let unread = self.notifications.unread_count();
        let is_notifications_open = self.active_shell_drawer == ActiveShellDrawer::Notifications;
        let is_profile_open = self.active_shell_drawer == ActiveShellDrawer::UserProfile;
        let theme_tooltip = theme_mode_tooltip(orbit_theme.mode, orbit_theme.is_dark);
        let notif_tooltip = notifications_tooltip(unread);

        let settings_btn = Button::new("sidebar-settings-btn")
            .ghost()
            .small()
            .selected(is_settings)
            .icon(IconName::Settings)
            .tooltip("Settings")
            .on_click(cx.listener(|this, _event, _window, cx| {
                this.select_workspace_view(WorkspaceView::Settings, cx);
            }));

        let theme_btn = Button::new("sidebar-theme-toggle-btn")
            .ghost()
            .small()
            .icon(theme_mode_kit_icon(orbit_theme.mode))
            .tooltip(theme_tooltip)
            .on_click(cx.listener(|this, _event, window, cx| {
                let next_mode = OrbitTheme::get(cx).mode.next();
                this.select_theme_mode(next_mode, window, cx);
            }));

        let notifications_btn = Button::new("sidebar-notifications-btn")
            .ghost()
            .small()
            .selected(is_notifications_open)
            .icon(IconName::Bell)
            .tooltip(notif_tooltip)
            .on_click(cx.listener(|this, _event, _window, cx| {
                this.active_shell_drawer
                    .toggle(ActiveShellDrawer::Notifications);
                cx.notify();
            }));

        let notifications_el: AnyElement = if unread > 0 {
            Badge::new()
                .dot()
                .child(notifications_btn)
                .into_any_element()
        } else {
            notifications_btn.into_any_element()
        };

        let profile_btn = Button::new("sidebar-profile-btn")
            .ghost()
            .small()
            .selected(is_profile_open)
            .icon(IconName::User)
            .tooltip("User Profile")
            .on_click(cx.listener(|this, _event, _window, cx| {
                this.active_shell_drawer
                    .toggle(ActiveShellDrawer::UserProfile);
                cx.notify();
            }));

        let github_btn = Button::new("sidebar-github-btn")
            .ghost()
            .small()
            .icon(IconName::GitBranch)
            .tooltip("GitHub Repository")
            .on_click(|_event, _window, cx| {
                cx.open_url(ORBIT_GITHUB_REPO_URL);
            });

        let container = if is_collapsed {
            v_flex().items_center()
        } else {
            h_flex().items_center().justify_between()
        };

        let controls = container
            .gap_1()
            .w_full()
            .when(ORBIT_SHELL_CHROME.show_activity_settings_btn, |el| {
                el.child(settings_btn)
            })
            .child(theme_btn)
            .child(notifications_el)
            .child(profile_btn)
            .child(github_btn);

        SidebarFooter::new().child(controls)
    }
}
