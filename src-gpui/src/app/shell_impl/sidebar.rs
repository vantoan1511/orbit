use gpui::{
    AnyElement, Context, CursorStyle, FontWeight, MouseButton, SharedString,
    assets::IconName,
    component::{
        ActiveTheme as _, Icon, Selectable as _, Side, Sizable as _,
        badge::Badge,
        button::{Button, ButtonVariants as _},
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
