use gpui::{AnyElement, Context, FontWeight, MouseButton, div, prelude::*, px};
use lucide_icons::Icon;
use orbit_core::config::OrbitConfig;

use super::super::*;
use crate::components::{TextInputProps, render_text_input};
use crate::icons::render_icon;
use crate::state::NamespaceLoadStatus;
use crate::theme::{OrbitTheme, apply_text_step};

impl OrbitShell {
    pub(crate) fn render_namespace_search_input(
        &self,
        theme: &OrbitTheme,
        _cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .px_3()
            .py_2()
            .border_b_1()
            .border_color(theme.border.default)
            .child(render_text_input(
                TextInputProps::new("namespace-search-input", &self.namespace_search_input)
                    .prefix_icon(Icon::Search)
                    .cleanable(true),
                theme,
            ))
            .into_any_element()
    }

    pub(crate) fn render_namespace_all_option(
        &self,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let control_hover = theme.surface.control_hover;
        let is_all = self.active_namespaced_view().is_none_or(|view| {
            self.resources
                .namespaces
                .view_filter(view)
                .is_all_namespaces()
        });

        div()
            .id("namespace-option-all")
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .px_2p5()
            .py_1p5()
            .rounded(theme.style.radius_control)
            .cursor_pointer()
            .when(is_all, |el| el.bg(theme.accent.soft))
            .hover(move |style| style.bg(control_hover))
            .on_click(cx.listener(|this, _event, _window, cx| {
                if let Some(view) = this.active_namespaced_view() {
                    let cleared = this
                        .resources
                        .namespaces
                        .select_all_namespaces_for_view(view);
                    this.apply_namespace_selection_change(view, cleared, cx);
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(render_icon(
                        Icon::Layers,
                        px(13.0),
                        if is_all {
                            theme.accent.accent
                        } else {
                            theme.text.secondary
                        },
                    ))
                    .child(
                        apply_text_step(div(), theme.typography.size_sm)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text.primary)
                            .child("All Namespaces"),
                    ),
            )
            .when(is_all, |el| {
                el.child(render_icon(Icon::Check, px(13.0), theme.accent.accent))
            })
            .into_any_element()
    }

    pub(crate) fn render_namespace_option_row(
        &self,
        idx: usize,
        ns: &orbit_core::kubernetes::models::NamespaceInfo,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let control_hover = theme.surface.control_hover;
        let ns_name = ns.name.clone();
        let is_selected = self.active_namespaced_view().is_some_and(|view| {
            self.resources
                .namespaces
                .view_filter(view)
                .active_selection()
                .iter()
                .any(|s| s == &ns_name)
        });
        let non_active_status = (ns.status != "Active").then(|| ns.status.clone());

        div()
            .id(("namespace-option-row", idx))
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .px_2p5()
            .py_1p5()
            .rounded(theme.style.radius_control)
            .cursor_pointer()
            .when(is_selected, |el| el.bg(theme.accent.soft))
            .hover(move |style| style.bg(control_hover))
            .on_click(cx.listener(move |this, _event, _window, cx| {
                if let Some(view) = this.active_namespaced_view() {
                    let updated = this
                        .resources
                        .namespaces
                        .toggle_namespace_for_view(view, &ns_name);
                    this.apply_namespace_selection_change(view, updated, cx);
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .min_w(px(0.0))
                    .child(
                        div()
                            .w(px(14.0))
                            .h(px(14.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(theme.style.radius_control)
                            .border_1()
                            .border_color(if is_selected {
                                theme.accent.accent
                            } else {
                                theme.border.strong
                            })
                            .when(is_selected, |el| {
                                el.bg(theme.accent.accent).child(render_icon(
                                    Icon::Check,
                                    px(10.0),
                                    theme.text.on_accent,
                                ))
                            }),
                    )
                    .child(
                        apply_text_step(div(), theme.typography.size_sm)
                            .font_weight(if is_selected {
                                FontWeight::MEDIUM
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(theme.text.primary)
                            .child(ns.name.clone()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .when_some(non_active_status, |el, phase| {
                        el.child(
                            apply_text_step(div(), theme.typography.size_xs)
                                .text_color(theme.semantic.warning.solid)
                                .child(phase),
                        )
                    })
                    .when(ns.is_system, |el| {
                        el.child(
                            apply_text_step(div(), theme.typography.size_xs)
                                .px_1p5()
                                .py_0p5()
                                .rounded(theme.style.radius_control)
                                .bg(theme.surface.bg_hover)
                                .text_color(theme.text.muted)
                                .child("system"),
                        )
                    }),
            )
            .into_any_element()
    }

    pub(crate) fn render_namespace_list_body(
        &self,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let control_hover = theme.surface.control_hover;
        let filtered = self.resources.namespaces.filtered_namespaces();
        let mut list = div()
            .id("namespace-dropdown-scroll-list")
            .flex()
            .flex_col()
            .gap_0p5()
            .p_1p5()
            .max_h(px(300.0))
            .overflow_y_scroll()
            .child(self.render_namespace_all_option(theme, cx));

        if self.resources.namespaces.status == NamespaceLoadStatus::Loading
            && self.resources.namespaces.namespaces.is_empty()
        {
            return list
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .px_3()
                        .py_3()
                        .text_color(theme.text.muted)
                        .child("Loading namespaces..."),
                )
                .into_any_element();
        }

        if self.resources.namespaces.status == NamespaceLoadStatus::Error {
            let err_msg = self
                .resources
                .namespaces
                .error_message
                .clone()
                .unwrap_or_else(|| "Failed to load namespaces.".to_string());
            return list
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .px_2p5()
                        .py_2()
                        .rounded(theme.style.radius_control)
                        .bg(theme.semantic.danger.soft)
                        .child(
                            apply_text_step(div(), theme.typography.size_xs)
                                .flex_1()
                                .text_color(theme.semantic.danger.solid)
                                .child(err_msg),
                        )
                        .child(
                            theme
                                .style_control(div().id("namespace-retry-btn"))
                                .px_2()
                                .py_1()
                                .cursor_pointer()
                                .hover(move |style| style.bg(control_hover))
                                .on_click(cx.listener(|this, _event, _window, cx| {
                                    if let Some(cmd) = this.resources.namespaces.begin_refresh() {
                                        this.dispatch_command(cmd);
                                    }
                                    cx.notify();
                                }))
                                .child(
                                    apply_text_step(div(), theme.typography.size_xs)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text.primary)
                                        .child("Retry"),
                                ),
                        ),
                )
                .into_any_element();
        }

        if filtered.is_empty() {
            let empty_msg = if self.resources.namespaces.search_query.trim().is_empty() {
                "No namespaces found in this cluster.".to_string()
            } else {
                format!(
                    "No namespaces match \"{}\".",
                    self.resources.namespaces.search_query.trim()
                )
            };
            return list
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .px_3()
                        .py_3()
                        .text_color(theme.text.muted)
                        .child(empty_msg),
                )
                .into_any_element();
        }

        for (idx, ns) in filtered.into_iter().enumerate() {
            list = list.child(self.render_namespace_option_row(idx, ns, theme, cx));
        }

        list.into_any_element()
    }

    pub(crate) fn render_namespace_dropdown_menu(
        &self,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        theme
            .style_overlay(div().id("namespace-dropdown-menu"))
            .w(px(320.0))
            .capture_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key.eq_ignore_ascii_case("escape") {
                    window.prevent_default();
                    cx.stop_propagation();
                    this.close_namespace_dropdown(window, cx);
                }
            }))
            .on_mouse_down(MouseButton::Left, |_event, _window, cx| {
                cx.stop_propagation();
            })
            .on_mouse_down(MouseButton::Right, |_event, _window, cx| {
                cx.stop_propagation();
            })
            .child(self.render_namespace_search_input(theme, cx))
            .child(self.render_namespace_list_body(theme, cx))
            .into_any_element()
    }

    pub(crate) fn render_workspace_view_header(
        &self,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let view = self.sidebar.active_view;
        let resource_kind = should_show_header_kind_badge(view)
            .then(|| view.resource_kind())
            .flatten();
        let show_namespace_trigger = should_show_in_view_namespace_trigger(
            &self.state.connection_state,
            self.tabs.active_tab().as_ref(),
        );

        div()
            .w_full()
            .flex()
            .items_start()
            .justify_between()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                apply_text_step(div(), theme.typography.size_lg)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme.text.primary)
                                    .child(view.label()),
                            )
                            .when_some(resource_kind, |el, kind| {
                                let color = theme.k8s_color(kind);
                                el.child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1p5()
                                        .px_2()
                                        .py_0p5()
                                        .rounded(theme.style.radius_control)
                                        .bg(theme.surface.bg_panel)
                                        .border_1()
                                        .border_color(theme.border.default)
                                        .child(render_icon(view.icon(), px(12.0), color))
                                        .child(
                                            apply_text_step(div(), theme.typography.size_2xs)
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(theme.text.secondary)
                                                .child(format!("{kind:?}")),
                                        ),
                                )
                            }),
                    )
                    .child(
                        apply_text_step(div(), theme.typography.size_xs)
                            .text_color(theme.text.secondary)
                            .child(view.description()),
                    ),
            )
            .when(show_namespace_trigger, |el| {
                el.child(self.render_namespace_trigger_control(theme, cx))
            })
            .into_any_element()
    }

    pub(crate) fn render_settings_workspace(
        &self,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let sidebar_status = if self.sidebar.is_collapsed {
            "Collapsed".to_string()
        } else {
            format!("Expanded ({:.0}px)", self.sidebar.panel_width)
        };
        let config_file_path = OrbitConfig::file_path().map(|p| p.display().to_string());
        let model = views::settings::SettingsViewModel {
            theme,
            resolved_system_is_dark: self.resolved_system_is_dark,
            enable_experience_features: self.enable_experience_features,
            config_file_path,
            sidebar_status,
            save_error: self.settings_error.as_deref(),
            dropdown: &self.settings_dropdown,
        };

        let mode_entity = cx.entity().clone();
        let exp_entity = cx.entity().clone();
        let reset_entity = cx.entity().clone();
        let toggle_dropdown_entity = cx.entity().clone();
        let hover_dropdown_entity = cx.entity().clone();

        let callbacks = views::settings::SettingsCallbacks {
            on_select_theme_mode: std::rc::Rc::new(move |mode, window, cx| {
                mode_entity.update(cx, |shell, cx| shell.select_theme_mode(mode, window, cx));
            }),
            on_toggle_experience_features: std::rc::Rc::new(move |enabled, _window, cx| {
                exp_entity.update(cx, |shell, cx| {
                    shell.toggle_experience_features(enabled, cx)
                });
            }),
            on_reset_appearance: std::rc::Rc::new(move |window, cx| {
                reset_entity.update(cx, |shell, cx| shell.reset_appearance_defaults(window, cx));
            }),
            on_toggle_dropdown: std::rc::Rc::new(move |kind, window, cx| {
                toggle_dropdown_entity.update(cx, |shell, cx| {
                    shell.state.close_dropdown();
                    shell.resources.namespaces.close_dropdown();
                    shell.dismiss_context_menu();
                    let current_theme = OrbitTheme::get(cx);
                    let current_index = match kind {
                        views::settings::SettingsDropdownKind::ThemeMode => {
                            views::settings::theme_mode_index(current_theme.mode)
                        }
                    };
                    shell.settings_dropdown.toggle(kind, current_index);
                    if shell.settings_dropdown.is_any_open() {
                        shell.focus_handle.focus(window, cx);
                    }
                    cx.notify();
                });
            }),
            on_hover_dropdown_option: std::rc::Rc::new(move |idx, _window, cx| {
                hover_dropdown_entity.update(cx, |shell, cx| {
                    if shell.settings_dropdown.highlighted_index != idx {
                        shell.settings_dropdown.set_highlight(idx);
                        cx.notify();
                    }
                });
            }),
        };

        views::settings::render_settings_view(&model, &callbacks)
    }

    pub(crate) fn render_connecting_workspace(
        cluster_id: &str,
        display_name: &str,
        theme: &OrbitTheme,
    ) -> AnyElement {
        let mono_font = theme.typography.mono_font(FontWeight::NORMAL);
        theme
            .style_card(div())
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.surface.bg_panel)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_3()
                    .p_6()
                    .child(
                        apply_text_step(div(), theme.typography.size_xs)
                            .px_3()
                            .py_1()
                            .rounded(theme.style.radius_control)
                            .bg(theme.semantic.warning.soft)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.semantic.warning.solid)
                            .child("CONNECTING"),
                    )
                    .child(
                        apply_text_step(div(), theme.typography.size_base)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("Connecting to {display_name}...")),
                    )
                    .child(
                        apply_text_step(div(), theme.typography.size_xs)
                            .font(mono_font)
                            .text_color(theme.text.muted)
                            .child(format!(
                                "Context: {cluster_id} • Probing Kubernetes API server (10s timeout)"
                            )),
                    ),
            )
            .into_any_element()
    }
}
