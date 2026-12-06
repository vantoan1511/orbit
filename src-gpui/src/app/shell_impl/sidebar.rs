
use gpui::{
    AnyElement, Context, CursorStyle, FontWeight, MouseButton, div, prelude::*, px,
};
use lucide_icons::Icon;

use crate::components::{
    ActiveShellDrawer, TextTooltip,
    notifications_tooltip,
};
use crate::icons::{render_icon, theme_mode_icon, theme_mode_tooltip};
use crate::navigation::{
    ACTIVITY_BAR_WIDTH, SidebarCategory, WorkspaceView,
};
use crate::state::ClusterConnectionState;
use crate::theme::{OrbitTheme, apply_text_step};
use super::super::*;

impl OrbitShell {
    pub(crate) fn render_activity_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = OrbitTheme::get(cx).clone();
        let nav = theme.nav_selection();
        let hover_bg = theme.surface.bg_hover;
        let is_settings = self.sidebar.active_view == WorkspaceView::Settings;

        let mut categories_col = div().flex().flex_col().items_center().gap_1p5().w_full();
        for (idx, category) in SidebarCategory::ALL.iter().copied().enumerate() {
            let is_active = !is_settings
                && self.sidebar.active_category == category
                && !self.sidebar.is_collapsed;
            let is_selected_category = !is_settings && self.sidebar.active_category == category;

            categories_col = categories_col.child(
                div()
                    .id(("activity-cat-btn", idx))
                    .relative()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .w(px(40.0))
                    .h(px(36.0))
                    .rounded(theme.style.radius_control)
                    .cursor_pointer()
                    .when(is_active, |el| el.bg(nav.active_bg))
                    .hover(move |style| style.bg(hover_bg))
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        let prev_view = this.sidebar.active_view;
                        this.sidebar.toggle_category(category);
                        if this.sidebar.active_view != prev_view {
                            this.select_workspace_view(this.sidebar.active_view, cx);
                        } else {
                            cx.notify();
                        }
                    }))
                    .when(is_selected_category, |el| {
                        el.child(
                            div()
                                .absolute()
                                .left(px(-8.0))
                                .top(px(6.0))
                                .bottom(px(6.0))
                                .w(px(2.0))
                                .rounded_full()
                                .bg(nav.indicator),
                        )
                    })
                    .child(render_icon(
                        category.icon(),
                        px(18.0),
                        if is_selected_category {
                            nav.active_fg
                        } else {
                            theme.text.secondary
                        },
                    )),
            );
        }

        div()
            .id("orbit-activity-bar")
            .w(px(ACTIVITY_BAR_WIDTH))
            .flex_shrink_0()
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .py_3()
            .gap_3()
            .bg(theme.surface.bg_sidebar)
            .border_r_1()
            .border_color(theme.border.default)
            .child(categories_col)
            .child(
                div()
                    .mt_auto()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1p5()
                    .when(ORBIT_SHELL_CHROME.show_activity_settings_btn, |el| {
                        el.child(
                            div()
                                .id("activity-settings-btn")
                                .relative()
                                .flex()
                                .items_center()
                                .justify_center()
                                .w(px(40.0))
                                .h(px(34.0))
                                .rounded(theme.style.radius_control)
                                .cursor_pointer()
                                .when(is_settings, |el| el.bg(nav.active_bg))
                                .hover(move |style| style.bg(hover_bg))
                                .tooltip(|_, cx| cx.new(|_| TextTooltip::new("Settings")).into())
                                .on_click(cx.listener(|this, _event, _window, cx| {
                                    this.select_workspace_view(WorkspaceView::Settings, cx);
                                }))
                                .when(is_settings, |el| {
                                    el.child(
                                        div()
                                            .absolute()
                                            .left(px(-8.0))
                                            .top(px(6.0))
                                            .bottom(px(6.0))
                                            .w(px(2.0))
                                            .rounded_full()
                                            .bg(nav.indicator),
                                    )
                                })
                                .child(render_icon(
                                    Icon::Settings,
                                    px(18.0),
                                    if is_settings {
                                        nav.active_fg
                                    } else {
                                        theme.text.secondary
                                    },
                                )),
                        )
                    })
                    .child({
                        let tooltip_label = theme_mode_tooltip(theme.mode, theme.is_dark);
                        div()
                            .id("activity-theme-toggle-btn")
                            .relative()
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(40.0))
                            .h(px(34.0))
                            .rounded(theme.style.radius_control)
                            .cursor_pointer()
                            .hover(move |style| style.bg(hover_bg))
                            .tooltip(move |_, cx| {
                                cx.new(|_| TextTooltip::new(tooltip_label.clone())).into()
                            })
                            .on_click(cx.listener(|this, _event, window, cx| {
                                let next_mode = OrbitTheme::get(cx).mode.next();
                                this.select_theme_mode(next_mode, window, cx);
                            }))
                            .child(render_icon(
                                theme_mode_icon(theme.mode),
                                px(18.0),
                                theme.text.secondary,
                            ))
                    })
                    .child({
                        let unread = self.notifications.unread_count();
                        let is_open = self.active_shell_drawer == ActiveShellDrawer::Notifications;
                        let tooltip_label = notifications_tooltip(unread);
                        div()
                            .id("activity-notifications-btn")
                            .relative()
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(40.0))
                            .h(px(34.0))
                            .rounded(theme.style.radius_control)
                            .cursor_pointer()
                            .when(is_open, |el| el.bg(nav.active_bg))
                            .hover(move |style| style.bg(hover_bg))
                            .tooltip(move |_, cx| {
                                cx.new(|_| TextTooltip::new(tooltip_label.clone())).into()
                            })
                            .on_click(cx.listener(|this, _event, _window, cx| {
                                this.active_shell_drawer
                                    .toggle(ActiveShellDrawer::Notifications);
                                cx.notify();
                            }))
                            .when(is_open, |el| {
                                el.child(
                                    div()
                                        .absolute()
                                        .left(px(-8.0))
                                        .top(px(6.0))
                                        .bottom(px(6.0))
                                        .w(px(2.0))
                                        .rounded_full()
                                        .bg(nav.indicator),
                                )
                            })
                            .child(render_icon(
                                Icon::Bell,
                                px(18.0),
                                if is_open {
                                    nav.active_fg
                                } else {
                                    theme.text.secondary
                                },
                            ))
                            .when(unread > 0, |el| {
                                el.child(
                                    div()
                                        .absolute()
                                        .top(px(6.0))
                                        .right(px(8.0))
                                        .w(px(7.0))
                                        .h(px(7.0))
                                        .rounded_full()
                                        .bg(theme.semantic.danger.solid),
                                )
                            })
                    })
                    .child({
                        let is_open = self.active_shell_drawer == ActiveShellDrawer::UserProfile;
                        div()
                            .id("activity-profile-btn")
                            .relative()
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(40.0))
                            .h(px(34.0))
                            .rounded(theme.style.radius_control)
                            .cursor_pointer()
                            .when(is_open, |el| el.bg(nav.active_bg))
                            .hover(move |style| style.bg(hover_bg))
                            .tooltip(|_, cx| cx.new(|_| TextTooltip::new("User Profile")).into())
                            .on_click(cx.listener(|this, _event, _window, cx| {
                                this.active_shell_drawer
                                    .toggle(ActiveShellDrawer::UserProfile);
                                cx.notify();
                            }))
                            .when(is_open, |el| {
                                el.child(
                                    div()
                                        .absolute()
                                        .left(px(-8.0))
                                        .top(px(6.0))
                                        .bottom(px(6.0))
                                        .w(px(2.0))
                                        .rounded_full()
                                        .bg(nav.indicator),
                                )
                            })
                            .child(render_icon(
                                Icon::User,
                                px(18.0),
                                if is_open {
                                    nav.active_fg
                                } else {
                                    theme.text.secondary
                                },
                            ))
                    })
                    .child(
                        div()
                            .id("activity-github-btn")
                            .relative()
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(40.0))
                            .h(px(34.0))
                            .rounded(theme.style.radius_control)
                            .cursor_pointer()
                            .hover(move |style| style.bg(hover_bg))
                            .tooltip(|_, cx| {
                                cx.new(|_| TextTooltip::new("GitHub Repository")).into()
                            })
                            .on_click(|_event, _window, cx| {
                                cx.open_url(ORBIT_GITHUB_REPO_URL);
                            })
                            .child(render_icon(Icon::GitBranch, px(18.0), theme.text.secondary)),
                    ),
            )
            .into_any_element()
    }

    pub(crate) fn render_clusters_sidebar_content(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = OrbitTheme::get(cx).clone();
        let nav = theme.nav_selection();
        let hover_bg = theme.surface.bg_hover;
        let mono_font = theme.typography.mono_font(FontWeight::NORMAL);

        if self.state.clusters.is_empty() {
            return div()
                .flex()
                .flex_col()
                .gap_2()
                .p_2()
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .px_1()
                        .text_color(theme.text.muted)
                        .child("No kubeconfig contexts found."),
                )
                .child(
                    theme
                        .style_control(div())
                        .id("sidebar-empty-add-cluster-btn")
                        .px_2p5()
                        .py_1p5()
                        .bg(theme.accent.accent)
                        .text_color(crate::theme::rgb_hex(0xffffff))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.accent.hover))
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap_1p5()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .on_click(cx.listener(|this, _event, window, cx| {
                            this.open_add_cluster_modal(window, cx);
                        }))
                        .child(render_icon(
                            Icon::Plus,
                            px(12.0),
                            crate::theme::rgb_hex(0xffffff),
                        ))
                        .child("Add Cluster"),
                )
                .into_any_element();
        }

        let mut list = div().flex().flex_col().gap_1();
        for (idx, cluster) in self.state.clusters.iter().enumerate() {
            let cluster_id = cluster.id.clone();
            let click_cluster_id = cluster_id.clone();
            let menu_cluster_id = cluster_id.clone();
            let is_active = self.state.active_cluster_id.as_deref() == Some(cluster_id.as_str());
            let can_reconnect = is_active
                && !matches!(
                    self.state.connection_state,
                    ClusterConnectionState::Connecting { .. }
                );
            let display = cluster_display_label(cluster);
            let dot_color = cluster_dot_color(cluster, &theme);

            list = list.child(
                div()
                    .id(("sidebar-cluster-item", idx))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px_2p5()
                    .py_1p5()
                    .rounded(theme.style.radius_control)
                    .cursor_pointer()
                    .when(is_active, |el| el.bg(nav.active_bg))
                    .hover(move |style| style.bg(hover_bg))
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        this.select_cluster(&click_cluster_id, cx);
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            let connect_entity = cx.entity().clone();
                            let connect_id = menu_cluster_id.clone();
                            let reconnect_entity = cx.entity().clone();
                            let disconnect_entity = cx.entity().clone();
                            let entries = build_cluster_sidebar_context_menu_entries(
                                is_active,
                                can_reconnect,
                                move |_window, cx| {
                                    connect_entity.update(cx, |shell, cx| {
                                        shell.select_cluster(&connect_id, cx);
                                    });
                                },
                                move |_window, cx| {
                                    reconnect_entity.update(cx, |shell, cx| {
                                        shell.reconnect_cluster(cx);
                                    });
                                },
                                move |_window, cx| {
                                    disconnect_entity.update(cx, |shell, cx| {
                                        shell.disconnect_cluster(cx);
                                    });
                                },
                            );
                            this.open_context_menu(event.position, entries, window, cx);
                        }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .min_w(px(0.0))
                            .child(
                                div()
                                    .w(px(8.0))
                                    .h(px(8.0))
                                    .rounded_full()
                                    .flex_shrink_0()
                                    .bg(dot_color),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .min_w(px(0.0))
                                    .child(
                                        apply_text_step(div(), theme.typography.size_xs)
                                            .font_weight(if is_active {
                                                FontWeight::SEMIBOLD
                                            } else {
                                                FontWeight::MEDIUM
                                            })
                                            .text_color(if is_active {
                                                nav.active_fg
                                            } else {
                                                theme.text.primary
                                            })
                                            .child(display),
                                    )
                                    .when_some(cluster.server_url.clone(), |el, url| {
                                        el.child(
                                            apply_text_step(div(), theme.typography.size_3xs)
                                                .font(mono_font.clone())
                                                .text_color(theme.text.muted)
                                                .child(url),
                                        )
                                    }),
                            ),
                    ),
            );
        }

        list = list.child(
            div()
                .id("sidebar-add-cluster-btn")
                .mt_1()
                .flex()
                .items_center()
                .gap_2()
                .px_2p5()
                .py_1p5()
                .rounded(theme.style.radius_control)
                .cursor_pointer()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.accent.accent)
                .hover(move |style| style.bg(hover_bg))
                .on_click(cx.listener(|this, _event, window, cx| {
                    this.open_add_cluster_modal(window, cx);
                }))
                .child(render_icon(Icon::Plus, px(12.0), theme.accent.accent))
                .child("Add Cluster"),
        );

        list.into_any_element()
    }

    pub(crate) fn render_nav_items_sidebar_content(
        &self,
        category: SidebarCategory,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = OrbitTheme::get(cx).clone();
        let nav = theme.nav_selection();
        let hover_bg = theme.surface.bg_hover;
        let mut list = div().flex().flex_col().gap_1();

        for (idx, item) in category.nav_items().iter().copied().enumerate() {
            let is_active = self.sidebar.active_view == item;
            let icon_color = nav_item_icon_color(item, is_active, &theme);

            list = list.child(
                div()
                    .id(("sidebar-nav-item", idx))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px_2p5()
                    .py_1p5()
                    .rounded(theme.style.radius_control)
                    .cursor_pointer()
                    .when(is_active, |el| el.bg(nav.active_bg))
                    .hover(move |style| style.bg(hover_bg))
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        this.select_workspace_view(item, cx);
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(render_icon(item.icon(), px(15.0), icon_color))
                            .child(
                                apply_text_step(div(), theme.typography.size_xs)
                                    .font_weight(if is_active {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::MEDIUM
                                    })
                                    .text_color(if is_active {
                                        nav.active_fg
                                    } else {
                                        theme.text.primary
                                    })
                                    .child(item.label()),
                            ),
                    ),
            );
        }

        list.into_any_element()
    }

    pub(crate) fn render_sidebar_panel(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let category = self.sidebar.visible_panel_category()?;
        let theme = OrbitTheme::get(cx).clone();

        let body = if category == SidebarCategory::Clusters {
            self.render_clusters_sidebar_content(cx)
        } else {
            self.render_nav_items_sidebar_content(category, cx)
        };

        Some(
            div()
                .id("orbit-sidebar-panel")
                .relative()
                .w(px(self.sidebar.panel_width))
                .flex_shrink_0()
                .h_full()
                .flex()
                .flex_col()
                .bg(theme.surface.bg_sidebar)
                .border_r_1()
                .border_color(theme.border.default)
                .child(
                    div()
                        .h(px(crate::components::TAB_BAR_HEIGHT))
                        .flex_shrink_0()
                        .px_3()
                        .border_b_1()
                        .border_color(theme.border.default)
                        .flex()
                        .items_center()
                        .child(
                            apply_text_step(div(), theme.typography.size_xs)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text.muted)
                                .child(category.label().to_ascii_uppercase()),
                        ),
                )
                .child(
                    div()
                        .id("sidebar-panel-scroll")
                        .flex_1()
                        .overflow_y_scroll()
                        .p_2()
                        .child(body),
                )
                .child(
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
                .into_any_element(),
        )
    }
}
