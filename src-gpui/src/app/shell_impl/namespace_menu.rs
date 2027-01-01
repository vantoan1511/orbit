use gpui::{AnyElement, Context, FontWeight, MouseButton, div, prelude::*, px};
use lucide_icons::Icon;

use super::super::*;
use crate::components::{TextInputProps, render_text_input};
use crate::icons::render_icon;
use crate::navigation::WorkspaceView;
use crate::state::NamespaceLoadStatus;
use crate::theme::{OrbitTheme, apply_text_step};

pub(crate) fn namespace_popover_id(tab_id: &str) -> String {
    format!("namespace-filter-popover-{tab_id}")
}

pub(crate) fn namespace_selector_btn_id(tab_id: &str) -> String {
    format!("namespace-selector-btn-{tab_id}")
}

pub(crate) fn namespace_dropdown_menu_id(tab_id: &str) -> String {
    format!("namespace-dropdown-menu-{tab_id}")
}

pub(crate) fn namespace_search_input_id(tab_id: &str) -> String {
    format!("namespace-search-input-{tab_id}")
}

pub(crate) fn namespace_scroll_list_id(tab_id: &str) -> String {
    format!("namespace-dropdown-scroll-list-{tab_id}")
}

pub(crate) fn namespace_option_all_id(tab_id: &str) -> String {
    format!("namespace-option-all-{tab_id}")
}

pub(crate) fn namespace_option_row_id(tab_id: &str, idx: usize) -> String {
    format!("namespace-option-row-{tab_id}-{idx}")
}

pub(crate) fn namespace_retry_btn_id(tab_id: &str) -> String {
    format!("namespace-retry-btn-{tab_id}")
}

impl OrbitShell {
    pub(crate) fn render_namespace_search_input(
        &self,
        tab_id: &str,
        theme: &OrbitTheme,
        _cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(entry) = self.namespace_search_inputs.get(tab_id) else {
            return div().into_any_element();
        };
        div()
            .px_3()
            .py_2()
            .border_b_1()
            .border_color(theme.border.default)
            .child(render_text_input(
                TextInputProps::new(namespace_search_input_id(tab_id), &entry.input)
                    .prefix_icon(Icon::Search)
                    .cleanable(true),
                theme,
            ))
            .into_any_element()
    }

    pub(crate) fn render_namespace_all_option(
        &self,
        tab_id: &str,
        view: WorkspaceView,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let control_hover = theme.surface.control_hover;
        let is_all = self
            .resources
            .namespaces
            .view_filter(view)
            .is_all_namespaces();

        let option = div()
            .id(gpui::SharedString::from(namespace_option_all_id(tab_id)))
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
            .on_click(cx.listener(move |this, _event, _window, cx| {
                let cleared = this
                    .resources
                    .namespaces
                    .select_all_namespaces_for_view(view);
                this.apply_namespace_selection_change(view, cleared, cx);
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
            });

        #[cfg(test)]
        let option = {
            use crate::test_harness::TestSupportExt as _;
            option.test_support()
        };

        option.into_any_element()
    }

    pub(crate) fn render_namespace_option_row(
        &self,
        tab_id: &str,
        view: WorkspaceView,
        idx: usize,
        ns: &orbit_core::kubernetes::models::NamespaceInfo,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let control_hover = theme.surface.control_hover;
        let ns_name = ns.name.clone();
        let is_selected = self
            .resources
            .namespaces
            .view_filter(view)
            .active_selection()
            .iter()
            .any(|s| s == &ns_name);
        let non_active_status = (ns.status != "Active").then(|| ns.status.clone());

        let row = div()
            .id(gpui::SharedString::from(namespace_option_row_id(
                tab_id, idx,
            )))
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
                let updated = this
                    .resources
                    .namespaces
                    .toggle_namespace_for_view(view, &ns_name);
                this.apply_namespace_selection_change(view, updated, cx);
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
            );

        #[cfg(test)]
        let row = {
            use crate::test_harness::TestSupportExt as _;
            row.test_support()
        };

        row.into_any_element()
    }

    pub(crate) fn render_namespace_list_body(
        &self,
        tab_id: &str,
        view: WorkspaceView,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let control_hover = theme.surface.control_hover;
        let filtered = self.resources.namespaces.filtered_namespaces_for(tab_id);
        let mut list = div()
            .id(gpui::SharedString::from(namespace_scroll_list_id(tab_id)))
            .flex()
            .flex_col()
            .gap_0p5()
            .p_1p5()
            .max_h(px(300.0))
            .overflow_y_scroll()
            .child(self.render_namespace_all_option(tab_id, view, theme, cx));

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
                                .style_control(
                                    div().id(gpui::SharedString::from(namespace_retry_btn_id(
                                        tab_id,
                                    ))),
                                )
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
            let query = self.resources.namespaces.search_query_for(tab_id).trim();
            let empty_msg = if query.is_empty() {
                "No namespaces found in this cluster.".to_string()
            } else {
                format!("No namespaces match \"{query}\".")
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
            list = list.child(self.render_namespace_option_row(tab_id, view, idx, ns, theme, cx));
        }

        list.into_any_element()
    }

    pub(crate) fn render_namespace_dropdown_menu(
        &self,
        tab_id: &str,
        view: WorkspaceView,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tab_id_for_esc = tab_id.to_string();
        let menu = div()
            .id(gpui::SharedString::from(namespace_dropdown_menu_id(
                tab_id,
            )))
            .w(px(320.0))
            .capture_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key.eq_ignore_ascii_case("escape") {
                    window.prevent_default();
                    cx.stop_propagation();
                    this.close_namespace_dropdown_for(&tab_id_for_esc, window, cx);
                }
            }))
            .on_mouse_down(MouseButton::Left, |_event, _window, cx| {
                cx.stop_propagation();
            })
            .on_mouse_down(MouseButton::Right, |_event, _window, cx| {
                cx.stop_propagation();
            })
            .child(self.render_namespace_search_input(tab_id, theme, cx))
            .child(self.render_namespace_list_body(tab_id, view, theme, cx));

        #[cfg(test)]
        let menu = {
            use crate::test_harness::TestSupportExt as _;
            menu.test_support()
        };

        menu.into_any_element()
    }

    pub(crate) fn render_workspace_view_header(
        &self,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tab = self
            .tabs
            .active_tab()
            .unwrap_or(crate::navigation::WorkspaceTab::View(
                self.sidebar.active_view,
            ));
        self.render_workspace_view_header_for_tab(&tab, theme, cx)
    }

    pub(crate) fn render_workspace_view_header_for_tab(
        &self,
        tab: &crate::navigation::WorkspaceTab,
        theme: &OrbitTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let view = tab.as_view().unwrap_or(self.sidebar.active_view);
        let resource_kind = should_show_header_kind_badge(view)
            .then(|| view.resource_kind())
            .flatten();
        let show_namespace_trigger =
            should_show_in_view_namespace_trigger(&self.state.connection_state, Some(tab));

        div()
            .w_full()
            .flex()
            .items_start()
            .justify_between()
            .gap_3()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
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
                el.child(self.render_namespace_trigger_control_for(
                    &tab.tab_id(),
                    view,
                    gpui::Anchor::TopRight,
                    theme,
                    cx,
                ))
            })
            .into_any_element()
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
