use std::collections::HashMap;

use gpui::component::{
    form::{field, v_form},
    input::InputState,
};
use gpui::{AnyElement, Entity, div, prelude::*};
use orbit_core::kubernetes::edit_forms::{EditFormModel, ServiceFormValues, ServicePortEntry};

use crate::theme::{OrbitTheme, apply_text_step};
use crate::views::edit::{
    EditFormSubTab, EditViewCallbacks, push_kv_specs, push_list_specs, render_input_or_placeholder,
    render_kv_editor_section, render_metadata_kv_sections, render_multi_sub_tab_bar,
    render_option_pills, render_repeatable_item_card, render_repeatable_list_panel,
    render_string_list_section, render_two_col_section,
};

const SERVICE_TYPES: &[&str] = &["ClusterIP", "NodePort", "LoadBalancer", "ExternalName"];
const EXTERNAL_TRAFFIC_POLICIES: &[&str] = &["Cluster", "Local"];
const SESSION_AFFINITY_OPTIONS: &[&str] = &["None", "ClientIP"];
const SERVICE_PROTOCOLS: &[&str] = &["TCP", "UDP", "SCTP"];

pub(super) fn collect_service_input_specs(
    v: &ServiceFormValues,
    specs: &mut Vec<(String, String, &'static str)>,
) {
    specs.push((
        "svc:cluster_ip".to_string(),
        v.cluster_ip.clone(),
        "e.g. 10.96.0.10 or None",
    ));
    specs.push((
        "svc:external_name".to_string(),
        v.external_name.clone(),
        "e.g. db.example.com",
    ));
    specs.push((
        "svc:load_balancer_ip".to_string(),
        v.load_balancer_ip.clone(),
        "e.g. 203.0.113.10",
    ));
    specs.push((
        "svc:session_affinity_timeout".to_string(),
        v.session_affinity_timeout.clone(),
        "10800 (1-86400)",
    ));
    push_list_specs(specs, "external_ips", &v.external_ips, "e.g. 198.51.100.1");
    push_kv_specs(
        specs,
        "selector",
        &v.selector,
        "Selector key",
        "Selector value",
    );
    for (idx, p) in v.ports.iter().enumerate() {
        specs.push((format!("svcport:{idx}:name"), p.name.clone(), "http"));
        specs.push((format!("svcport:{idx}:port"), p.port.clone(), "80"));
        specs.push((
            format!("svcport:{idx}:target_port"),
            p.target_port.clone(),
            "8080 or http",
        ));
        specs.push((
            format!("svcport:{idx}:node_port"),
            p.node_port.clone(),
            "30080",
        ));
        specs.push((
            format!("svcport:{idx}:app_protocol"),
            p.app_protocol.clone(),
            "http",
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

pub(super) fn apply_service_input_value(
    v: &mut ServiceFormValues,
    field_id: &str,
    value: String,
) -> bool {
    match field_id {
        "svc:cluster_ip" => {
            v.cluster_ip = value;
            return true;
        }
        "svc:external_name" => {
            v.external_name = value;
            return true;
        }
        "svc:load_balancer_ip" => {
            v.load_balancer_ip = value;
            return true;
        }
        "svc:session_affinity_timeout" => {
            v.session_affinity_timeout = value;
            return true;
        }
        _ => {}
    }
    if let Some(rest) = field_id.strip_prefix("svcport:") {
        let mut parts = rest.split(':');
        if let (Some(idx), Some(field)) = (
            parts.next().and_then(|s| s.parse::<usize>().ok()),
            parts.next(),
        ) && let Some(port) = v.ports.get_mut(idx)
        {
            match field {
                "name" => port.name = value,
                "port" => port.port = value,
                "target_port" => port.target_port = value,
                "node_port" => port.node_port = value,
                "app_protocol" => port.app_protocol = value,
                _ => return false,
            }
            return true;
        }
    }
    false
}

pub(super) fn render_service_form(
    active_sub_tab: EditFormSubTab,
    svc: &ServiceFormValues,
    inputs: &HashMap<String, Entity<InputState>>,
    disabled: bool,
    theme: &OrbitTheme,
    callbacks: &EditViewCallbacks,
) -> AnyElement {
    let tabs = [
        (EditFormSubTab::General, "General"),
        (EditFormSubTab::Selector, "Selector"),
        (EditFormSubTab::Ports, "Ports"),
        (EditFormSubTab::Metadata, "Metadata"),
    ];
    let active = if tabs.iter().any(|(t, _)| *t == active_sub_tab) {
        active_sub_tab
    } else {
        EditFormSubTab::General
    };

    let tab_bar = render_multi_sub_tab_bar(
        "svc-subtab",
        active,
        &tabs,
        theme,
        &callbacks.on_select_sub_tab,
    );
    let body = match active {
        EditFormSubTab::General => render_service_general(svc, inputs, disabled, theme, callbacks),
        EditFormSubTab::Selector => {
            if svc.service_type == "ExternalName" {
                render_two_col_section(
                    "Pod Selector",
                    "ExternalName services proxy DNS directly and do not use pod selectors.",
                    theme,
                    apply_text_step(div(), theme.typography.size_xs)
                        .text_color(theme.text.muted)
                        .child("Selectors are omitted when Service type is ExternalName.")
                        .into_any_element(),
                )
            } else {
                render_two_col_section(
                    "Pod Selector",
                    "Label selector matching target pods for this Service.",
                    theme,
                    render_kv_editor_section(
                        "selector",
                        "Selector Labels",
                        "Add Selector",
                        &svc.selector,
                        inputs,
                        disabled,
                        theme,
                        &callbacks.on_mutate_form,
                    ),
                )
            }
        }
        EditFormSubTab::Ports => render_service_ports(svc, inputs, disabled, theme, callbacks),
        EditFormSubTab::Metadata => render_metadata_kv_sections(
            &svc.labels,
            &svc.annotations,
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

fn render_service_general(
    svc: &ServiceFormValues,
    inputs: &HashMap<String, Entity<InputState>>,
    disabled: bool,
    theme: &OrbitTheme,
    callbacks: &EditViewCallbacks,
) -> AnyElement {
    let is_external = svc.service_type == "ExternalName";
    let supports_traffic_policy = matches!(svc.service_type.as_str(), "NodePort" | "LoadBalancer");
    let is_lb = svc.service_type == "LoadBalancer";
    let is_client_ip = svc.session_affinity == "ClientIP";

    let mut routing_form =
        v_form().child(field().label("Service Type").child(render_option_pills(
            "svc-type",
            SERVICE_TYPES,
            &svc.service_type,
            disabled,
            false,
            &callbacks.on_mutate_form,
            |opt, m| {
                if let EditFormModel::Service(s) = m {
                    s.service_type = opt.to_string();
                }
            },
        )));

    if is_external {
        routing_form = routing_form.child(field().label("External Name").required(true).child(
            render_input_or_placeholder(inputs, "svc:external_name", disabled, theme),
        ));
    } else {
        routing_form = routing_form.child(field().label("Cluster IP").child(
            render_input_or_placeholder(inputs, "svc:cluster_ip", disabled, theme),
        ));
    }

    if supports_traffic_policy {
        routing_form = routing_form.child(field().label("External Traffic Policy").child(
            render_option_pills(
                "svc-ext-traffic",
                EXTERNAL_TRAFFIC_POLICIES,
                &svc.external_traffic_policy,
                disabled,
                false,
                &callbacks.on_mutate_form,
                |opt, m| {
                    if let EditFormModel::Service(s) = m {
                        s.external_traffic_policy = opt.to_string();
                    }
                },
            ),
        ));
    }

    if is_lb {
        routing_form = routing_form.child(field().label("LoadBalancer IP").child(
            render_input_or_placeholder(inputs, "svc:load_balancer_ip", disabled, theme),
        ));
    }

    let mut affinity_form =
        v_form().child(field().label("Session Affinity").child(render_option_pills(
            "svc-affinity",
            SESSION_AFFINITY_OPTIONS,
            &svc.session_affinity,
            disabled,
            false,
            &callbacks.on_mutate_form,
            |opt, m| {
                if let EditFormModel::Service(s) = m {
                    s.session_affinity = opt.to_string();
                }
            },
        )));
    if is_client_ip {
        affinity_form = affinity_form.child(field().label("Timeout Seconds").child(
            render_input_or_placeholder(inputs, "svc:session_affinity_timeout", disabled, theme),
        ));
    }

    div()
        .flex()
        .flex_col()
        .gap_8()
        .child(render_two_col_section(
            "Service Routing",
            "Service exposure type, IP allocation, and external traffic routing.",
            theme,
            routing_form.into_any_element(),
        ))
        .child(render_two_col_section(
            "External IPs",
            "Optional static external IP addresses routed to cluster nodes.",
            theme,
            render_string_list_section(
                "external_ips",
                "External IPs",
                "Add IP",
                &svc.external_ips,
                inputs,
                disabled,
                theme,
                &callbacks.on_mutate_form,
            ),
        ))
        .child(render_two_col_section(
            "Session Affinity",
            "Control client stickiness across backend pods.",
            theme,
            affinity_form.into_any_element(),
        ))
        .into_any_element()
}

fn render_service_ports(
    svc: &ServiceFormValues,
    inputs: &HashMap<String, Entity<InputState>>,
    disabled: bool,
    theme: &OrbitTheme,
    callbacks: &EditViewCallbacks,
) -> AnyElement {
    let show_node_port = matches!(svc.service_type.as_str(), "NodePort" | "LoadBalancer");
    let mut rows = div().flex().flex_col().gap_3();

    if svc.ports.is_empty() {
        rows = rows.child(
            apply_text_step(div(), theme.typography.size_xs)
                .text_color(theme.text.muted)
                .child("No ports configured."),
        );
    } else {
        for (idx, p) in svc.ports.iter().enumerate() {
            let mut row_form = v_form()
                .child(field().label("Name").child(render_input_or_placeholder(
                    inputs,
                    &format!("svcport:{idx}:name"),
                    disabled,
                    theme,
                )))
                .child(field().label("Protocol").child(render_option_pills(
                    &format!("svc-port-proto-{idx}"),
                    SERVICE_PROTOCOLS,
                    &p.protocol,
                    disabled,
                    false,
                    &callbacks.on_mutate_form,
                    move |opt, m| {
                        if let EditFormModel::Service(s) = m
                            && let Some(port) = s.ports.get_mut(idx)
                        {
                            port.protocol = opt.to_string();
                        }
                    },
                )))
                .child(
                    field()
                        .label("Port")
                        .required(true)
                        .child(render_input_or_placeholder(
                            inputs,
                            &format!("svcport:{idx}:port"),
                            disabled,
                            theme,
                        )),
                )
                .child(
                    field()
                        .label("Target Port")
                        .child(render_input_or_placeholder(
                            inputs,
                            &format!("svcport:{idx}:target_port"),
                            disabled,
                            theme,
                        )),
                );

            if show_node_port {
                row_form = row_form.child(field().label("Node Port").child(
                    render_input_or_placeholder(
                        inputs,
                        &format!("svcport:{idx}:node_port"),
                        disabled,
                        theme,
                    ),
                ));
            }

            row_form = row_form.child(field().label("App Protocol").child(
                render_input_or_placeholder(
                    inputs,
                    &format!("svcport:{idx}:app_protocol"),
                    disabled,
                    theme,
                ),
            ));

            rows = rows.child(render_repeatable_item_card(
                format!("Port #{}", idx + 1),
                format!("svcport-remove-{idx}"),
                disabled,
                false,
                row_form.into_any_element(),
                theme,
                &callbacks.on_mutate_form,
                move |m| {
                    if let EditFormModel::Service(s) = m
                        && idx < s.ports.len()
                    {
                        s.ports.remove(idx);
                    }
                },
            ));
        }
    }

    let container = render_repeatable_list_panel(
        "Service Ports",
        "svcport-add-btn",
        "Add Port",
        disabled,
        rows.into_any_element(),
        theme,
        &callbacks.on_mutate_form,
        |m| {
            if let EditFormModel::Service(s) = m {
                s.ports.push(ServicePortEntry::default());
            }
        },
    );

    render_two_col_section(
        "Ports",
        "Map incoming service ports to container target ports.",
        theme,
        container,
    )
}
