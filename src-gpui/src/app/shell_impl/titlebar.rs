
use gpui::{
    Anchor, AnyElement, Context, FontWeight, MouseButton, Window, anchored, deferred, div, point, prelude::*, px,
};
use lucide_icons::Icon;

use crate::components::{
    TITLEBAR_CONTROL_HEIGHT, TextTooltip,
};
use crate::icons::render_icon;
use crate::theme::{OrbitTheme, apply_text_step};
use super::super::*;

impl OrbitShell {
    pub(crate) fn render_anchored_dropdown(menu: AnyElement) -> AnyElement {
        deferred(
            anchored()
                .anchor(Anchor::TopLeft)
                .offset(point(px(0.0), px(4.0)))
                .snap_to_window_with_margin(px(8.0))
                .child(menu),
        )
        .with_priority(2)
        .into_any_element()
    }

    pub(crate) fn render_dropdown_backdrop(
        &self,
        id: &'static str,
        on_close: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + Copy + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .id(id)
            .absolute()
            .inset_0()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _event, window, cx| {
                    cx.stop_propagation();
                    on_close(this, window, cx);
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _event, window, cx| {
                    cx.stop_propagation();
                    on_close(this, window, cx);
                    cx.notify();
                }),
            )
            .into_any_element()
    }

    pub(crate) fn render_namespace_trigger_control(
        &self,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let control_hover = theme.surface.control_hover;
        let ns_pres = namespace_trigger_presentation(
            &self.resources.namespaces,
            self.tabs.active_view(),
            theme,
        );
        let ns_chevron = dropdown_chevron_icon(self.resources.namespaces.dropdown_open);
        let ns_trigger = theme
            .style_control(div().id("namespace-selector-btn"))
            .flex()
            .items_center()
            .gap_1p5()
            .h(px(TITLEBAR_CONTROL_HEIGHT))
            .px(theme.typography.control_padding_x_sm)
            .hover(move |style| style.bg(control_hover))
            .when(self.resources.namespaces.dropdown_open, |el| {
                el.border_color(theme.accent.accent)
            })
            .cursor_pointer()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _event, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    this.dismiss_context_menu();
                    this.state.close_dropdown();
                    this.settings_dropdown.close();
                    this.toggle_namespace_dropdown(window, cx);
                }),
            )
            .child(render_icon(Icon::Layers, px(13.0), ns_pres.indicator_color))
            .child(
                apply_text_step(div(), theme.typography.size_xs)
                    .font_weight(FontWeight::MEDIUM)
                    .max_w(px(180.0))
                    .truncate()
                    .text_color(if ns_pres.is_filtered {
                        theme.text.primary
                    } else {
                        theme.text.secondary
                    })
                    .child(ns_pres.label),
            )
            .when(ns_pres.is_loading, |el| {
                el.child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .text_color(theme.text.muted)
                        .child("…"),
                )
            })
            .when(ns_pres.is_error, |el| {
                el.child(render_icon(
                    Icon::TriangleAlert,
                    px(12.0),
                    theme.semantic.danger.solid,
                ))
            })
            .child(render_icon(ns_chevron, px(13.0), theme.text.secondary));

        #[cfg(test)]
        let ns_trigger = {
            use gpui::test::TestSupportExt as _;
            ns_trigger.test_support()
        };

        div()
            .flex()
            .flex_col()
            .child(ns_trigger)
            .when(self.resources.namespaces.dropdown_open, |el| {
                el.child(Self::render_anchored_dropdown(
                    self.render_namespace_dropdown_menu(theme, cx),
                ))
            })
            .into_any_element()
    }

    pub(crate) fn render_titlebar_left_controls(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = OrbitTheme::get(cx).clone();
        let presentation = format_cluster_status(&self.state, &theme);
        let cluster_chevron = dropdown_chevron_icon(self.state.dropdown_open);
        let control_hover = theme.surface.control_hover;

        let cluster_trigger = theme
            .style_control(div().id("cluster-switcher-btn"))
            .flex()
            .items_center()
            .gap_2()
            .h(px(TITLEBAR_CONTROL_HEIGHT))
            .px(theme.typography.control_padding_x_sm)
            .hover(move |style| style.bg(control_hover))
            .when(self.state.dropdown_open, |el| {
                el.border_color(theme.accent.accent)
            })
            .cursor_pointer()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _event, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    this.dismiss_context_menu();
                    this.resources.namespaces.close_dropdown();
                    this.settings_dropdown.close();
                    this.state.toggle_dropdown();
                    cx.notify();
                }),
            )
            .child(
                div()
                    .w(px(8.0))
                    .h(px(8.0))
                    .rounded_full()
                    .flex_shrink_0()
                    .bg(presentation.color),
            )
            .child(
                apply_text_step(div(), theme.typography.size_xs)
                    .font_weight(FontWeight::MEDIUM)
                    .max_w(px(220.0))
                    .truncate()
                    .child(presentation.pill_label),
            )
            .child(
                apply_text_step(div(), theme.typography.size_xs)
                    .text_color(theme.text.muted)
                    .flex_shrink_0()
                    .child(presentation.status_label),
            )
            .child(render_icon(cluster_chevron, px(13.0), theme.text.secondary));

        #[cfg(test)]
        let cluster_trigger = {
            use gpui::test::TestSupportExt as _;
            cluster_trigger.test_support()
        };

        let cluster_control =
            div()
                .flex()
                .flex_col()
                .child(cluster_trigger)
                .when(self.state.dropdown_open, |el| {
                    el.child(Self::render_anchored_dropdown(
                        self.render_cluster_dropdown_menu(&theme, cx),
                    ))
                });

        div()
            .flex()
            .items_center()
            .gap_1p5()
            .child(cluster_control)
            .into_any_element()
    }

    pub(crate) fn render_titlebar_right_controls(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = OrbitTheme::get(cx).clone();
        let control_hover = theme.surface.control_hover;
        let is_refreshing = self.is_active_view_loading();

        let command_palette_btn = theme
            .style_control(div().id("command-palette-trigger-btn"))
            .flex()
            .items_center()
            .gap_1p5()
            .h(px(TITLEBAR_CONTROL_HEIGHT))
            .px(theme.typography.control_padding_x_sm)
            .hover(move |style| style.bg(control_hover))
            .cursor_pointer()
            .occlude()
            .tooltip(|_window, cx| {
                cx.new(|_| {
                    TextTooltip::new(format!(
                        "Command Palette ({})",
                        primary_shortcut_label("K")
                    ))
                })
                .into()
            })
            .on_mouse_down(MouseButton::Left, |_event, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(cx.listener(|this, _event, window, cx| {
                this.toggle_command_palette(window, cx);
            }))
            .child(render_icon(Icon::Search, px(13.0), theme.text.muted))
            .child(
                apply_text_step(div(), theme.typography.size_xs)
                    .text_color(theme.text.muted)
                    .child("Search..."),
            )
            .child(
                apply_text_step(div(), theme.typography.size_3xs)
                    .px_1p5()
                    .py(px(1.0))
                    .rounded(theme.style.radius_control)
                    .bg(theme.surface.bg_panel)
                    .border_1()
                    .border_color(theme.border.default)
                    .font(theme.typography.mono_font(FontWeight::MEDIUM))
                    .text_color(theme.text.muted)
                    .child(primary_shortcut_label("K")),
            );

        let refresh_btn = theme
            .style_control(div().id("refresh-clusters-btn"))
            .flex()
            .items_center()
            .gap_1p5()
            .h(px(TITLEBAR_CONTROL_HEIGHT))
            .px(theme.typography.control_padding_x_sm)
            .when(is_refreshing, |el| el.opacity(0.6))
            .when(!is_refreshing, |el| {
                el.hover(move |style| style.bg(control_hover))
                    .cursor_pointer()
            })
            .occlude()
            .tooltip(|_window, cx| cx.new(|_| TextTooltip::new("Refresh workspace (R)")).into())
            .on_mouse_down(MouseButton::Left, |_event, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(cx.listener(|this, _event, _window, cx| {
                if !this.is_active_view_loading() {
                    this.refresh_workspace(cx);
                }
            }))
            .child(render_icon(
                Icon::RefreshCw,
                px(13.0),
                if is_refreshing {
                    theme.text.muted
                } else {
                    theme.text.secondary
                },
            ))
            .child(
                apply_text_step(div(), theme.typography.size_xs)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if is_refreshing {
                        theme.text.muted
                    } else {
                        theme.text.primary
                    })
                    .child(if is_refreshing {
                        "Refreshing..."
                    } else {
                        "Refresh"
                    }),
            );

        let switch_btn = theme
            .style_control(div().id("switch-to-old-ui"))
            .flex()
            .items_center()
            .gap_1p5()
            .h(px(TITLEBAR_CONTROL_HEIGHT))
            .px(theme.typography.control_padding_x_sm)
            .hover(move |style| style.bg(control_hover))
            .cursor_pointer()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_event, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(cx.listener(|_this, _event, _window, cx| {
                cx.quit();
            }))
            .child(render_icon(Icon::LogOut, px(13.0), theme.text.secondary))
            .child(
                apply_text_step(div(), theme.typography.size_xs)
                    .font_weight(FontWeight::MEDIUM)
                    .child("Switch to Old UI"),
            );

        #[cfg(test)]
        let (command_palette_btn, refresh_btn, switch_btn) = {
            use gpui::test::TestSupportExt as _;
            (
                command_palette_btn.test_support(),
                refresh_btn.test_support(),
                switch_btn.test_support(),
            )
        };

        div()
            .flex()
            .items_center()
            .gap_1p5()
            .child(command_palette_btn)
            .child(refresh_btn)
            .child(switch_btn)
            .into_any_element()
    }

    pub(crate) fn render_error_banner(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.state.error_banner_dismissed {
            return None;
        }
        let message = self.state.kubeconfig_error.as_ref()?.clone();
        let theme = OrbitTheme::get(cx).clone();
        let control_hover = theme.surface.control_hover;

        Some(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .px_4()
                .py_2p5()
                .rounded(theme.style.radius_control)
                .bg(theme.semantic.danger.soft)
                .border_1()
                .border_color(theme.semantic.danger.solid)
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
                                .child(render_icon(
                                    Icon::CircleAlert,
                                    px(13.0),
                                    theme.semantic.danger.solid,
                                ))
                                .child(
                                    apply_text_step(div(), theme.typography.size_xs)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.semantic.danger.solid)
                                        .child("KUBECONFIG ERROR"),
                                ),
                        )
                        .child(
                            apply_text_step(div(), theme.typography.size_xs)
                                .text_color(theme.text.primary)
                                .child(message),
                        ),
                )
                .child(
                    div()
                        .id("dismiss-error-banner-btn")
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_2()
                        .py_1()
                        .rounded(theme.style.radius_control)
                        .cursor_pointer()
                        .text_color(theme.text.secondary)
                        .hover(move |style| style.bg(control_hover))
                        .on_click(cx.listener(|this, _event, _window, cx| {
                            this.state.dismiss_error_banner();
                            cx.notify();
                        }))
                        .child(render_icon(Icon::X, px(12.0), theme.text.secondary))
                        .child(apply_text_step(div(), theme.typography.size_xs).child("Dismiss")),
                )
                .into_any_element(),
        )
    }

    pub(crate) fn render_cluster_dropdown_menu(
        &self,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let control_hover = theme.surface.control_hover;
        let mono_font = theme.typography.mono_font(FontWeight::NORMAL);
        let mut list = div().flex().flex_col().gap_1().p_1p5();

        if self.state.clusters.is_empty() {
            list = list.child(
                apply_text_step(div(), theme.typography.size_xs)
                    .px_3()
                    .py_4()
                    .text_color(theme.text.muted)
                    .child("No kubeconfig contexts found in ~/.kube/config or custom kubeconfig paths."),
            );
        } else {
            for (idx, cluster) in self.state.clusters.iter().enumerate() {
                let cluster_id = cluster.id.clone();
                let is_active =
                    self.state.active_cluster_id.as_deref() == Some(cluster_id.as_str());
                let display = cluster_display_label(cluster);
                let show_raw = display != cluster.name;
                let dot_color = cluster_dot_color(cluster, theme);

                list = list.child(
                    div()
                        .id(("dropdown-cluster-row", idx))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .px_3()
                        .py_2()
                        .rounded(theme.style.radius_control)
                        .cursor_pointer()
                        .when(is_active, |el| el.bg(theme.accent.soft))
                        .hover(move |style| style.bg(control_hover))
                        .on_click(cx.listener(move |this, _event, _window, cx| {
                            this.select_cluster(&cluster_id, cx);
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2p5()
                                .child(div().w(px(8.0)).h(px(8.0)).rounded_full().bg(dot_color))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap_0p5()
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_2()
                                                .child(
                                                    apply_text_step(
                                                        div(),
                                                        theme.typography.size_sm,
                                                    )
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .child(display),
                                                )
                                                .when(show_raw, |el| {
                                                    el.child(
                                                        apply_text_step(
                                                            div(),
                                                            theme.typography.size_xs,
                                                        )
                                                        .font(mono_font.clone())
                                                        .text_color(theme.text.muted)
                                                        .child(cluster.name.clone()),
                                                    )
                                                }),
                                        )
                                        .when_some(cluster.server_url.clone(), |el, url| {
                                            el.child(
                                                apply_text_step(div(), theme.typography.size_xs)
                                                    .font(mono_font.clone())
                                                    .text_color(theme.text.secondary)
                                                    .child(url),
                                            )
                                        }),
                                ),
                        )
                        .when(is_active, |el| {
                            el.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(render_icon(Icon::Check, px(12.0), theme.accent.accent))
                                    .child(
                                        apply_text_step(div(), theme.typography.size_xs)
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.accent.accent)
                                            .child("Active"),
                                    ),
                            )
                        }),
                );
            }
        }

        theme
            .style_overlay(div().id("cluster-dropdown-menu"))
            .w(px(400.0))
            .max_h(px(420.0))
            .overflow_y_scroll()
            .on_mouse_down(MouseButton::Left, |_event, _window, cx| {
                cx.stop_propagation();
            })
            .on_mouse_down(MouseButton::Right, |_event, _window, cx| {
                cx.stop_propagation();
            })
            .child(
                apply_text_step(div(), theme.typography.size_xs)
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(theme.border.default)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text.muted)
                    .child(format!(
                        "KUBECONFIG CONTEXTS ({})",
                        self.state.clusters.len()
                    )),
            )
            .child(list)
            .child(
                div()
                    .border_t_1()
                    .border_color(theme.border.default)
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .id("dropdown-add-cluster-btn")
                            .px_3()
                            .py_2()
                            .flex()
                            .items_center()
                            .gap_2()
                            .cursor_pointer()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.accent.accent)
                            .hover(move |s| s.bg(control_hover))
                            .on_click(cx.listener(|this, _event, window, cx| {
                                this.open_add_cluster_modal(window, cx);
                            }))
                            .child(render_icon(Icon::Plus, px(12.0), theme.accent.accent))
                            .child("Add Cluster"),
                    )
                    .when(dropdown_can_disconnect(&self.state), |el| {
                        el.child(
                            div()
                                .id("dropdown-disconnect-cluster-btn")
                                .px_3()
                                .py_2()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .cursor_pointer()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.semantic.danger.solid)
                                .hover(move |s| s.bg(control_hover))
                                .on_click(cx.listener(|this, _event, _window, cx| {
                                    this.disconnect_cluster(cx);
                                }))
                                .child(render_icon(
                                    Icon::Unplug,
                                    px(12.0),
                                    theme.semantic.danger.solid,
                                ))
                                .child("Disconnect"),
                        )
                    }),
            )
            .into_any_element()
    }
}
