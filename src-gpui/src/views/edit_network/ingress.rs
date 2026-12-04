use std::collections::HashMap;
use std::rc::Rc;

use gpui::component::{
    Disableable as _, Sizable as _,
    button::Button,
    form::{field, v_form},
    input::InputState,
};
use gpui::{AnyElement, Entity, SharedString, div, prelude::*, px};
use lucide_icons::Icon;
use orbit_core::kubernetes::edit_forms::{
    EditFormModel, IngressFormValues, IngressPathEntry, IngressRuleGroupEntry, IngressTlsEntry,
};

use crate::icons::render_icon;
use crate::theme::{OrbitTheme, apply_text_step};
use crate::views::edit::{
    EditFormSubTab, EditViewCallbacks, push_kv_specs, render_input_or_placeholder,
    render_metadata_kv_sections, render_multi_sub_tab_bar, render_option_pills,
    render_repeatable_item_card, render_repeatable_list_panel, render_two_col_section,
};

const INGRESS_PATH_TYPES: &[&str] = &["Prefix", "Exact", "ImplementationSpecific"];

pub(super) fn collect_ingress_input_specs(
    v: &IngressFormValues,
    specs: &mut Vec<(String, String, &'static str)>,
) {
    specs.push((
        "ing:class_name".to_string(),
        v.ingress_class_name.clone(),
        "e.g. nginx",
    ));
    specs.push((
        "ing:default_svc_name".to_string(),
        v.default_backend_service_name.clone(),
        "Service name",
    ));
    specs.push((
        "ing:default_svc_port".to_string(),
        v.default_backend_service_port.clone(),
        "80 or http",
    ));
    for (g_idx, group) in v.rules.iter().enumerate() {
        specs.push((
            format!("ingrule:{g_idx}:host"),
            group.host.clone(),
            "e.g. app.example.com or *.example.com",
        ));
        for (p_idx, p) in group.paths.iter().enumerate() {
            specs.push((
                format!("ingpath:{g_idx}:{p_idx}:path"),
                p.path.clone(),
                "/api",
            ));
            specs.push((
                format!("ingpath:{g_idx}:{p_idx}:service_name"),
                p.service_name.clone(),
                "Service name",
            ));
            specs.push((
                format!("ingpath:{g_idx}:{p_idx}:service_port"),
                p.service_port.clone(),
                "80 or http",
            ));
        }
    }
    for (t_idx, tls) in v.tls.iter().enumerate() {
        specs.push((
            format!("ingtls:{t_idx}:secret_name"),
            tls.secret_name.clone(),
            "TLS secret name",
        ));
        specs.push((
            format!("ingtls:{t_idx}:hosts"),
            tls.hosts.clone(),
            "app.example.com, *.example.com",
        ));
    }
    push_kv_specs(specs, "labels", &v.labels, "Label key", "Label value");
    push_kv_specs(
        specs,
        "annotations",
        &v.annotations,
        "Annotation key",
        "Annotation value",
    );
}

pub(super) fn apply_ingress_input_value(
    v: &mut IngressFormValues,
    field_id: &str,
    value: String,
) -> bool {
    match field_id {
        "ing:class_name" => {
            v.ingress_class_name = value;
            return true;
        }
        "ing:default_svc_name" => {
            v.default_backend_service_name = value;
            return true;
        }
        "ing:default_svc_port" => {
            v.default_backend_service_port = value;
            return true;
        }
        _ => {}
    }
    if let Some(rest) = field_id.strip_prefix("ingrule:") {
        let mut parts = rest.split(':');
        if let (Some(g_idx), Some("host")) = (
            parts.next().and_then(|s| s.parse::<usize>().ok()),
            parts.next(),
        ) && let Some(group) = v.rules.get_mut(g_idx)
        {
            group.host = value;
            return true;
        }
    }
    if let Some(rest) = field_id.strip_prefix("ingpath:") {
        let mut parts = rest.split(':');
        if let (Some(g_idx), Some(p_idx), Some(field)) = (
            parts.next().and_then(|s| s.parse::<usize>().ok()),
            parts.next().and_then(|s| s.parse::<usize>().ok()),
            parts.next(),
        ) && let Some(group) = v.rules.get_mut(g_idx)
            && let Some(path) = group.paths.get_mut(p_idx)
        {
            match field {
                "path" => path.path = value,
                "service_name" => path.service_name = value,
                "service_port" => path.service_port = value,
                _ => return false,
            }
            return true;
        }
    }
    if let Some(rest) = field_id.strip_prefix("ingtls:") {
        let mut parts = rest.split(':');
        if let (Some(t_idx), Some(field)) = (
            parts.next().and_then(|s| s.parse::<usize>().ok()),
            parts.next(),
        ) && let Some(tls) = v.tls.get_mut(t_idx)
        {
            match field {
                "secret_name" => tls.secret_name = value,
                "hosts" => tls.hosts = value,
                _ => return false,
            }
            return true;
        }
    }
    false
}

pub(super) fn render_ingress_form(
    active_sub_tab: EditFormSubTab,
    ing: &IngressFormValues,
    inputs: &HashMap<String, Entity<InputState>>,
    disabled: bool,
    theme: &OrbitTheme,
    callbacks: &EditViewCallbacks,
) -> AnyElement {
    let tabs = [
        (EditFormSubTab::General, "General"),
        (EditFormSubTab::Rules, "Rules"),
        (EditFormSubTab::Tls, "TLS"),
        (EditFormSubTab::Metadata, "Metadata"),
    ];
    let active = if tabs.iter().any(|(t, _)| *t == active_sub_tab) {
        active_sub_tab
    } else {
        EditFormSubTab::General
    };

    let tab_bar = render_multi_sub_tab_bar(
        "ing-subtab",
        active,
        &tabs,
        theme,
        &callbacks.on_select_sub_tab,
    );
    let body = match active {
        EditFormSubTab::General => render_ingress_general(inputs, disabled, theme),
        EditFormSubTab::Rules => render_ingress_rules(ing, inputs, disabled, theme, callbacks),
        EditFormSubTab::Tls => render_ingress_tls(ing, inputs, disabled, theme, callbacks),
        EditFormSubTab::Metadata => render_metadata_kv_sections(
            &ing.labels,
            &ing.annotations,
            inputs,
            disabled,
            theme,
            &callbacks.on_mutate_form,
        ),
        _ => div().into_any_element(),
    };

    div()
        .flex()
        .flex_col()
        .gap_6()
        .child(tab_bar)
        .child(body)
        .into_any_element()
}

fn render_ingress_general(
    inputs: &HashMap<String, Entity<InputState>>,
    disabled: bool,
    theme: &OrbitTheme,
) -> AnyElement {
    let class_form = v_form()
        .child(
            field()
                .label("Ingress Class Name")
                .child(render_input_or_placeholder(
                    inputs,
                    "ing:class_name",
                    disabled,
                    theme,
                )),
        )
        .into_any_element();

    let default_backend_form = v_form()
        .child(
            field()
                .label("Service Name")
                .child(render_input_or_placeholder(
                    inputs,
                    "ing:default_svc_name",
                    disabled,
                    theme,
                )),
        )
        .child(
            field()
                .label("Service Port")
                .child(render_input_or_placeholder(
                    inputs,
                    "ing:default_svc_port",
                    disabled,
                    theme,
                )),
        )
        .into_any_element();

    div()
        .flex()
        .flex_col()
        .gap_8()
        .child(render_two_col_section(
            "Ingress Controller",
            "Specify the IngressClass responsible for reconciling this Ingress.",
            theme,
            class_form,
        ))
        .child(render_two_col_section(
            "Default Backend",
            "Fallback service receiving requests that do not match any HTTP rule.",
            theme,
            default_backend_form,
        ))
        .into_any_element()
}

fn render_ingress_rules(
    ing: &IngressFormValues,
    inputs: &HashMap<String, Entity<InputState>>,
    disabled: bool,
    theme: &OrbitTheme,
    callbacks: &EditViewCallbacks,
) -> AnyElement {
    let mut groups_el = div().flex().flex_col().gap_4();

    if ing.rules.is_empty() {
        groups_el = groups_el.child(
            apply_text_step(div(), theme.typography.size_xs)
                .text_color(theme.text.muted)
                .child("No HTTP rules configured."),
        );
    } else {
        for (g_idx, group) in ing.rules.iter().enumerate() {
            let add_path = Rc::clone(&callbacks.on_mutate_form);
            let mut paths_el = div().flex().flex_col().gap_2();

            for (p_idx, p) in group.paths.iter().enumerate() {
                let path_form =
                    v_form()
                        .child(field().label("Path").required(true).child(
                            render_input_or_placeholder(
                                inputs,
                                &format!("ingpath:{g_idx}:{p_idx}:path"),
                                disabled,
                                theme,
                            ),
                        ))
                        .child(field().label("Path Type").child(render_option_pills(
                            &format!("ing-pathtype-{g_idx}-{p_idx}"),
                            INGRESS_PATH_TYPES,
                            &p.path_type,
                            disabled,
                            false,
                            &callbacks.on_mutate_form,
                            move |opt, m| {
                                if let EditFormModel::Ingress(i) = m
                                    && let Some(g) = i.rules.get_mut(g_idx)
                                    && let Some(path) = g.paths.get_mut(p_idx)
                                {
                                    path.path_type = opt.to_string();
                                }
                            },
                        )))
                        .child(field().label("Service Name").required(true).child(
                            render_input_or_placeholder(
                                inputs,
                                &format!("ingpath:{g_idx}:{p_idx}:service_name"),
                                disabled,
                                theme,
                            ),
                        ))
                        .child(field().label("Service Port").required(true).child(
                            render_input_or_placeholder(
                                inputs,
                                &format!("ingpath:{g_idx}:{p_idx}:service_port"),
                                disabled,
                                theme,
                            ),
                        ));

                paths_el = paths_el.child(render_repeatable_item_card(
                    format!("Path #{}", p_idx + 1),
                    format!("ingpath-remove-{g_idx}-{p_idx}"),
                    disabled,
                    true,
                    path_form.into_any_element(),
                    theme,
                    &callbacks.on_mutate_form,
                    move |m| {
                        if let EditFormModel::Ingress(i) = m
                            && let Some(g) = i.rules.get_mut(g_idx)
                            && p_idx < g.paths.len()
                        {
                            g.paths.remove(p_idx);
                        }
                    },
                ));
            }

            let group_body = div()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    v_form().child(field().label("Host").child(render_input_or_placeholder(
                        inputs,
                        &format!("ingrule:{g_idx}:host"),
                        disabled,
                        theme,
                    ))),
                )
                .child(paths_el)
                .child(
                    Button::new(SharedString::from(format!("ingpath-add-{g_idx}")))
                        .outline()
                        .small()
                        .disabled(disabled)
                        .on_click(move |_, window, cx| {
                            add_path(
                                Box::new(move |m| {
                                    if let EditFormModel::Ingress(i) = m
                                        && let Some(g) = i.rules.get_mut(g_idx)
                                    {
                                        g.paths.push(IngressPathEntry::default());
                                    }
                                }),
                                true,
                                window,
                                cx,
                            );
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(render_icon(Icon::Plus, px(12.0), theme.text.secondary))
                                .child("Add Path"),
                        ),
                )
                .into_any_element();

            groups_el = groups_el.child(render_repeatable_item_card(
                format!("Host Rule #{}", g_idx + 1),
                format!("ingrule-remove-{g_idx}"),
                disabled,
                false,
                group_body,
                theme,
                &callbacks.on_mutate_form,
                move |m| {
                    if let EditFormModel::Ingress(i) = m
                        && g_idx < i.rules.len()
                    {
                        i.rules.remove(g_idx);
                    }
                },
            ));
        }
    }

    let container = render_repeatable_list_panel(
        "HTTP Routing Rules",
        "ingrule-add-btn",
        "Add Host Rule",
        disabled,
        groups_el.into_any_element(),
        theme,
        &callbacks.on_mutate_form,
        |m| {
            if let EditFormModel::Ingress(i) = m {
                i.rules.push(IngressRuleGroupEntry {
                    host: String::new(),
                    paths: vec![IngressPathEntry::default()],
                });
            }
        },
    );

    render_two_col_section(
        "HTTP Rules",
        "Route incoming HTTP hosts and paths to backend Kubernetes Services.",
        theme,
        container,
    )
}

fn render_ingress_tls(
    ing: &IngressFormValues,
    inputs: &HashMap<String, Entity<InputState>>,
    disabled: bool,
    theme: &OrbitTheme,
    callbacks: &EditViewCallbacks,
) -> AnyElement {
    let mut rows = div().flex().flex_col().gap_3();

    if ing.tls.is_empty() {
        rows = rows.child(
            apply_text_step(div(), theme.typography.size_xs)
                .text_color(theme.text.muted)
                .child("No TLS certificates configured."),
        );
    } else {
        for idx in 0..ing.tls.len() {
            let tls_form = v_form()
                .child(
                    field()
                        .label("Secret Name")
                        .child(render_input_or_placeholder(
                            inputs,
                            &format!("ingtls:{idx}:secret_name"),
                            disabled,
                            theme,
                        )),
                )
                .child(field().label("Hosts (comma-separated)").child(
                    render_input_or_placeholder(
                        inputs,
                        &format!("ingtls:{idx}:hosts"),
                        disabled,
                        theme,
                    ),
                ));

            rows = rows.child(render_repeatable_item_card(
                format!("TLS Entry #{}", idx + 1),
                format!("ingtls-remove-{idx}"),
                disabled,
                false,
                tls_form.into_any_element(),
                theme,
                &callbacks.on_mutate_form,
                move |m| {
                    if let EditFormModel::Ingress(i) = m
                        && idx < i.tls.len()
                    {
                        i.tls.remove(idx);
                    }
                },
            ));
        }
    }

    let container = render_repeatable_list_panel(
        "TLS Certificates",
        "ingtls-add-btn",
        "Add TLS Entry",
        disabled,
        rows.into_any_element(),
        theme,
        &callbacks.on_mutate_form,
        |m| {
            if let EditFormModel::Ingress(i) = m {
                i.tls.push(IngressTlsEntry::default());
            }
        },
    );

    render_two_col_section(
        "TLS Termination",
        "Attach TLS secrets and covered hostnames for HTTPS traffic.",
        theme,
        container,
    )
}
