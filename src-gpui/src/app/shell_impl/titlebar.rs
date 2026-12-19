use gpui::component::{Sizable as _, alert::Alert};
use gpui::{
    Anchor, AnyElement, App, ClickEvent, Context, FontWeight, MouseButton, SharedString, Window,
    anchored, deferred, div, point, prelude::*, px,
};
use lucide_icons::Icon;

use super::super::*;
use crate::components::{TITLEBAR_CONTROL_HEIGHT, TextTooltip};
use crate::icons::render_icon;
use crate::state::{ClusterBridgeCommand, KUBECONFIG_ERROR_BANNER_ID, WorkspaceBanner};
use crate::theme::{OrbitTheme, apply_text_step};

pub(crate) type BannerCloseHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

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
            self.active_namespaced_view(),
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

    pub(crate) fn render_titlebar_sidebar_toggle(&self, cx: &mut Context<Self>) -> AnyElement {
        let toggle_btn = gpui::component::sidebar::SidebarToggleButton::new()
            .collapsed(self.sidebar.is_collapsed)
            .accessibility_label("Toggle sidebar")
            .on_click(cx.listener(|this, _event, _window, cx| {
                this.sidebar.toggle_collapse();
                cx.notify();
            }));

        let wrapper = div()
            .id("titlebar-sidebar-toggle-btn")
            .flex()
            .items_center()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_event, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .child(toggle_btn);

        #[cfg(test)]
        let wrapper = {
            use gpui::test::TestSupportExt as _;
            wrapper.test_support()
        };

        wrapper.into_any_element()
    }

    pub(crate) fn render_titlebar_center_controls(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = OrbitTheme::get(cx).clone();
        let control_hover = theme.surface.control_hover;

        let command_palette_btn = theme
            .style_control(div().id("command-palette-trigger-btn"))
            .w(px(320.0))
            .max_w_full()
            .h(px(TITLEBAR_CONTROL_HEIGHT))
            .px(theme.typography.control_padding_x_sm)
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .hover(move |style| style.bg(control_hover))
            .cursor_pointer()
            .occlude()
            .tooltip(|_window, cx| {
                cx.new(|_| {
                    TextTooltip::new(format!("Command Palette ({})", primary_shortcut_label("K")))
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
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .child(render_icon(Icon::Search, px(13.0), theme.text.muted))
                    .child(
                        apply_text_step(div(), theme.typography.size_xs)
                            .text_color(theme.text.muted)
                            .child("Search..."),
                    ),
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

        #[cfg(test)]
        let command_palette_btn = {
            use gpui::test::TestSupportExt as _;
            command_palette_btn.test_support()
        };

        command_palette_btn.into_any_element()
    }

    pub(crate) fn render_titlebar_update_control(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let version = self.app_update.staged_version()?.to_string();
        let applying = self.app_update.is_applying();
        let theme = OrbitTheme::get(cx).clone();
        let hover_bg = theme.accent.selection;

        let mut btn = div()
            .id("app-update-restart-btn")
            .h(px(TITLEBAR_CONTROL_HEIGHT))
            .px(theme.typography.control_padding_x_sm)
            .rounded(theme.style.radius_control)
            .bg(theme.accent.soft)
            .flex()
            .items_center()
            .gap_1p5()
            .occlude()
            .tooltip(move |_window, cx| {
                let text = if applying {
                    format!("Applying update v{version}…")
                } else {
                    format!("Update v{version} ready — click to restart Orbit")
                };
                cx.new(|_| TextTooltip::new(text)).into()
            })
            .on_mouse_down(MouseButton::Left, |_event, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .child(render_icon(Icon::RefreshCw, px(12.0), theme.accent.accent))
            .child(
                apply_text_step(div(), theme.typography.size_xs)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.accent.accent)
                    .child(if applying {
                        "Updating…"
                    } else {
                        "Restart to update"
                    }),
            );

        if applying {
            btn = btn.opacity(0.6);
        } else {
            btn = btn
                .cursor_pointer()
                .hover(move |style| style.bg(hover_bg))
                .on_click(cx.listener(|this, _event, _window, cx| {
                    this.restart_to_update(cx);
                }));
        }

        Some(btn.into_any_element())
    }

    fn build_titlebar_safe_mode_pill(
        id: &'static str,
        icon: Icon,
        label: impl Into<SharedString>,
        colors: (gpui::Rgba, gpui::Rgba),
        tooltip_text: &'static str,
        theme: &OrbitTheme,
    ) -> gpui::Stateful<gpui::Div> {
        let (bg, fg) = colors;
        div()
            .id(id)
            .h(px(TITLEBAR_CONTROL_HEIGHT))
            .px(theme.typography.control_padding_x_sm)
            .rounded(theme.style.radius_control)
            .bg(bg)
            .flex()
            .items_center()
            .gap_1p5()
            .occlude()
            .tooltip(move |_window, cx| cx.new(|_| TextTooltip::new(tooltip_text)).into())
            .on_mouse_down(MouseButton::Left, |_event, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .child(render_icon(icon, px(12.0), fg))
            .child(
                apply_text_step(div(), theme.typography.size_xs)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(fg)
                    .child(label.into()),
            )
    }

    pub(crate) fn render_titlebar_safe_mode_control(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.is_active_cluster_safe_mode() {
            return None;
        }
        let theme = OrbitTheme::get(cx).clone();
        let remaining = self.active_cluster_safe_mode_remaining();
        let label = crate::state::format_titlebar_safe_mode_label(remaining);
        let hover_bg = theme.surface.control_hover;

        if remaining.is_some() {
            let warning = (theme.semantic.warning.soft, theme.semantic.warning.solid);
            let status_pill = Self::build_titlebar_safe_mode_pill(
                "titlebar-safe-mode-pill",
                Icon::LockOpen,
                label,
                warning,
                "Production Safe Mode temporarily unlocked — mutations allowed",
                &theme,
            );
            let lock_btn = Self::build_titlebar_safe_mode_pill(
                "titlebar-safe-mode-lock-btn",
                Icon::Lock,
                "Lock",
                warning,
                "Re-lock Production Safe Mode immediately",
                &theme,
            )
            .hover(move |style| style.bg(hover_bg))
            .cursor_pointer()
            .on_click(cx.listener(|this, _event, _window, cx| {
                this.lock_safe_mode_now(cx);
            }));

            Some(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(status_pill)
                    .child(lock_btn)
                    .into_any_element(),
            )
        } else {
            let danger = (theme.semantic.danger.soft, theme.semantic.danger.solid);
            let locked_pill = Self::build_titlebar_safe_mode_pill(
                "titlebar-safe-mode-pill",
                Icon::Lock,
                label,
                danger,
                "Production Safe Mode is active — click to temporarily unlock",
                &theme,
            )
            .hover(move |style| style.bg(hover_bg))
            .cursor_pointer()
            .on_click(cx.listener(|this, _event, _window, cx| {
                this.open_active_cluster_safe_mode_unlock_modal(cx);
            }));

            Some(locked_pill.into_any_element())
        }
    }

    pub(crate) fn render_titlebar_status_controls(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let safe_mode = self.render_titlebar_safe_mode_control(cx);
        let update = self.render_titlebar_update_control(cx);
        match (safe_mode, update) {
            (None, None) => None,
            (Some(el), None) | (None, Some(el)) => Some(el),
            (Some(safe_el), Some(update_el)) => Some(
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .child(safe_el)
                    .child(update_el)
                    .into_any_element(),
            ),
        }
    }

    pub(crate) fn dismiss_workspace_banner(&mut self, banner_id: &str, cx: &mut Context<Self>) {
        if banner_id == KUBECONFIG_ERROR_BANNER_ID {
            self.state.dismiss_error_banner();
        }
        if let Some(persist_id) = self.banners.dismiss(banner_id) {
            self.dispatch_command(ClusterBridgeCommand::DismissBanner {
                banner_id: persist_id,
            });
        }
        cx.notify();
    }

    pub(crate) fn build_workspace_banner_alert(
        banner: &WorkspaceBanner,
        on_close: Option<BannerCloseHandler>,
    ) -> Alert {
        let mut alert = Alert::new(
            SharedString::from(format!("workspace-banner-{}", banner.id)),
            banner.message.clone(),
        )
        .with_variant(banner.variant.to_alert_variant())
        .banner()
        .small();

        if banner.closable
            && let Some(handler) = on_close
        {
            alert = alert.on_close(move |event, window, cx| handler(event, window, cx));
        }

        alert
    }

    pub(crate) fn render_workspace_banners(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let visible = self.banners.visible_banners();
        if visible.is_empty() {
            return None;
        }

        let mut stack = div().flex().flex_col().w_full().flex_shrink_0();
        for banner in visible {
            let banner_id = banner.id.clone();
            let shell_entity = cx.entity().clone();
            let on_close: Option<BannerCloseHandler> = if banner.closable {
                Some(Box::new(move |_event, _window, cx| {
                    let id = banner_id.clone();
                    shell_entity.update(cx, |shell, cx| {
                        shell.dismiss_workspace_banner(&id, cx);
                    });
                }))
            } else {
                None
            };
            stack = stack.child(Self::build_workspace_banner_alert(banner, on_close));
        }

        Some(stack.into_any_element())
    }

    fn restart_to_update(&mut self, cx: &mut Context<Self>) {
        if let Some(staged) = self.app_update.begin_apply() {
            self.dispatch_command(ClusterBridgeCommand::ApplyStagedUpdate { staged });
            cx.notify();
        }
    }
}
