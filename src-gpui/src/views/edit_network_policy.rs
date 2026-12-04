use std::collections::HashMap;
use std::rc::Rc;

use gpui::component::{
    Disableable as _, Sizable as _,
    button::Button,
    form::{field, v_form},
    input::InputState,
    switch::Switch,
};
use gpui::{AnyElement, Entity, FontWeight, SharedString, div, prelude::*, px};
use lucide_icons::Icon;
use orbit_core::kubernetes::edit_forms::{
    EditFormModel, KeyValueEntry, NetworkPolicyFormValues, NetworkPolicyPeerEntry,
    NetworkPolicyPortEntry, NetworkPolicyRuleEntry,
};

use crate::icons::render_icon;
use crate::theme::{OrbitTheme, apply_text_step};
use crate::views::edit::{
    EditFormSubTab, EditSessionState, EditViewCallbacks, push_kv_specs, push_list_specs,
    render_input_or_placeholder, render_kv_editor_section, render_metadata_kv_sections,
    render_multi_sub_tab_bar, render_option_pills, render_repeatable_item_card,
    render_repeatable_list_panel, render_string_list_section, render_two_col_section,
};

const NP_PROTOCOLS: &[&str] = &["TCP", "UDP", "SCTP"];

fn parse_np_peer_group(group: &str) -> Option<(bool, usize, usize, &str)> {
    let rest = group.strip_prefix("np-")?;
    let mut parts = rest.split('-');
    let is_egress = match parts.next()? {
        "in" => false,
        "eg" => true,
        _ => return None,
    };
    let rule_idx = parts.next()?.parse::<usize>().ok()?;
    if parts.next()? != "p" {
        return None;
    }
    let peer_idx = parts.next()?.parse::<usize>().ok()?;
    let field = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    Some((is_egress, rule_idx, peer_idx, field))
}

pub fn network_policy_kv_vec_mut<'a>(
    model: &'a mut EditFormModel,
    group: &str,
) -> Option<&'a mut Vec<KeyValueEntry>> {
    let EditFormModel::NetworkPolicy(np) = model else {
        return None;
    };
    match group {
        "pod_selector" => return Some(&mut np.pod_selector),
        "labels" => return Some(&mut np.labels),
        "annotations" => return Some(&mut np.annotations),
        _ => {}
    }
    let (is_egress, rule_idx, peer_idx, field) = parse_np_peer_group(group)?;
    let rules = if is_egress {
        &mut np.egress_rules
    } else {
        &mut np.ingress_rules
    };
    let peer = rules.get_mut(rule_idx)?.peers.get_mut(peer_idx)?;
    match field {
        "pod" => Some(&mut peer.pod_selector),
        "ns" => Some(&mut peer.namespace_selector),
        _ => None,
    }
}

pub fn network_policy_list_vec_mut<'a>(
    model: &'a mut EditFormModel,
    group: &str,
) -> Option<&'a mut Vec<String>> {
    let EditFormModel::NetworkPolicy(np) = model else {
        return None;
    };
    let (is_egress, rule_idx, peer_idx, field) = parse_np_peer_group(group)?;
    if field != "except" {
        return None;
    }
    let rules = if is_egress {
        &mut np.egress_rules
    } else {
        &mut np.ingress_rules
    };
    Some(
        &mut rules
            .get_mut(rule_idx)?
            .peers
            .get_mut(peer_idx)?
            .ip_block_except,
    )
}

fn collect_rules_specs(
    dir: &str,
    rules: &[NetworkPolicyRuleEntry],
    specs: &mut Vec<(String, String, &'static str)>,
) {
    for (r_idx, rule) in rules.iter().enumerate() {
        for (p_idx, peer) in rule.peers.iter().enumerate() {
            push_kv_specs(
                specs,
                &format!("np-{dir}-{r_idx}-p-{p_idx}-pod"),
                &peer.pod_selector,
                "Label key",
                "Label value",
            );
            push_kv_specs(
                specs,
                &format!("np-{dir}-{r_idx}-p-{p_idx}-ns"),
                &peer.namespace_selector,
                "Label key",
                "Label value",
            );
            specs.push((
                format!("nprule:{dir}:{r_idx}:peer:{p_idx}:cidr"),
                peer.ip_block_cidr.clone(),
                "e.g. 10.0.0.0/8 or 2001:db8::/32",
            ));
            push_list_specs(
                specs,
                &format!("np-{dir}-{r_idx}-p-{p_idx}-except"),
                &peer.ip_block_except,
                "e.g. 10.0.1.0/24",
            );
        }
        for (k_idx, port) in rule.ports.iter().enumerate() {
            specs.push((
                format!("nprule:{dir}:{r_idx}:port:{k_idx}:port"),
                port.port.clone(),
                "e.g. 8080 or http",
            ));
            specs.push((
                format!("nprule:{dir}:{r_idx}:port:{k_idx}:end_port"),
                port.end_port.clone(),
                "Optional endPort (>= port)",
            ));
        }
    }
}

pub fn collect_network_policy_input_specs(
    form: &EditFormModel,
    specs: &mut Vec<(String, String, &'static str)>,
) -> bool {
    let EditFormModel::NetworkPolicy(np) = form else {
        return false;
    };
    push_kv_specs(
        specs,
        "pod_selector",
        &np.pod_selector,
        "Label key",
        "Label value",
    );
    collect_rules_specs("in", &np.ingress_rules, specs);
    collect_rules_specs("eg", &np.egress_rules, specs);
    push_kv_specs(specs, "labels", &np.labels, "Label key", "Label value");
    push_kv_specs(
        specs,
        "annotations",
        &np.annotations,
        "Annotation key",
        "Annotation value",
    );
    true
}

pub fn apply_network_policy_input_value(
    form: &mut EditFormModel,
    field_id: &str,
    value: String,
) -> bool {
    let EditFormModel::NetworkPolicy(np) = form else {
        return false;
    };
    let Some(rest) = field_id.strip_prefix("nprule:") else {
        return false;
    };
    let mut parts = rest.split(':');
    let Some(dir) = parts.next() else {
        return false;
    };
    let rules = match dir {
        "in" => &mut np.ingress_rules,
        "eg" => &mut np.egress_rules,
        _ => return false,
    };
    let Some(r_idx) = parts.next().and_then(|s| s.parse::<usize>().ok()) else {
        return false;
    };
    let Some(rule) = rules.get_mut(r_idx) else {
        return false;
    };
    let Some(kind) = parts.next() else {
        return false;
    };
    let Some(item_idx) = parts.next().and_then(|s| s.parse::<usize>().ok()) else {
        return false;
    };
    let Some(field) = parts.next() else {
        return false;
    };

    match (kind, field) {
        ("peer", "cidr") => {
            if let Some(peer) = rule.peers.get_mut(item_idx) {
                peer.ip_block_cidr = value;
                return true;
            }
        }
        ("port", "port") => {
            if let Some(port) = rule.ports.get_mut(item_idx) {
                port.port = value;
                return true;
            }
        }
        ("port", "end_port") => {
            if let Some(port) = rule.ports.get_mut(item_idx) {
                port.end_port = value;
                return true;
            }
        }
        _ => {}
    }
    false
}

pub fn render_network_policy_form_body(
    session: &EditSessionState,
    form_model: &EditFormModel,
    inputs: &HashMap<String, Entity<InputState>>,
    disabled: bool,
    theme: &OrbitTheme,
    callbacks: &EditViewCallbacks,
) -> Option<AnyElement> {
    let EditFormModel::NetworkPolicy(np) = form_model else {
        return None;
    };

    let tabs = [
        (EditFormSubTab::General, "General"),
        (EditFormSubTab::Ingress, "Ingress"),
        (EditFormSubTab::Egress, "Egress"),
        (EditFormSubTab::Metadata, "Metadata"),
    ];
    let active = if tabs.iter().any(|(t, _)| *t == session.active_sub_tab) {
        session.active_sub_tab
    } else {
        EditFormSubTab::General
    };

    let tab_bar = render_multi_sub_tab_bar(
        "np-subtab",
        active,
        &tabs,
        theme,
        &callbacks.on_select_sub_tab,
    );
    let body = match active {
        EditFormSubTab::General => render_np_general(np, inputs, disabled, theme, callbacks),
        EditFormSubTab::Ingress => {
            render_np_rules_section(false, &np.ingress_rules, inputs, disabled, theme, callbacks)
        }
        EditFormSubTab::Egress => {
            render_np_rules_section(true, &np.egress_rules, inputs, disabled, theme, callbacks)
        }
        EditFormSubTab::Metadata => render_metadata_kv_sections(
            &np.labels,
            &np.annotations,
            inputs,
            disabled,
            theme,
            &callbacks.on_mutate_form,
        ),
        _ => div().into_any_element(),
    };

    Some(
        div()
            .flex()
            .flex_col()
            .gap_6()
            .child(tab_bar)
            .child(body)
            .into_any_element(),
    )
}

fn render_policy_type_toggle(
    is_egress: bool,
    checked: bool,
    disabled: bool,
    theme: &OrbitTheme,
    callbacks: &EditViewCallbacks,
) -> AnyElement {
    let (id, label, description) = if is_egress {
        (
            "np-policy-egress",
            "Egress",
            "Isolate outgoing traffic from selected pods according to Egress rules.",
        )
    } else {
        (
            "np-policy-ingress",
            "Ingress",
            "Isolate incoming traffic to selected pods according to Ingress rules.",
        )
    };
    let mutate = Rc::clone(&callbacks.on_mutate_form);
    div()
        .w_full()
        .p_3()
        .rounded(theme.style.radius_control)
        .bg(theme.surface.bg_panel)
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .child(
            div()
                .flex()
                .flex_col()
                .gap_0p5()
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text.primary)
                        .child(label),
                )
                .child(
                    apply_text_step(div(), theme.typography.size_2xs)
                        .text_color(theme.text.muted)
                        .child(description),
                ),
        )
        .child(
            Switch::new(id)
                .checked(checked)
                .disabled(disabled)
                .on_click(move |val, window, cx| {
                    let next = *val;
                    mutate(
                        Box::new(move |m| {
                            if let EditFormModel::NetworkPolicy(np) = m {
                                if is_egress {
                                    np.policy_egress = next;
                                } else {
                                    np.policy_ingress = next;
                                }
                            }
                        }),
                        false,
                        window,
                        cx,
                    );
                }),
        )
        .into_any_element()
}

fn render_np_general(
    np: &NetworkPolicyFormValues,
    inputs: &HashMap<String, Entity<InputState>>,
    disabled: bool,
    theme: &OrbitTheme,
    callbacks: &EditViewCallbacks,
) -> AnyElement {
    let policy_toggles = div()
        .flex()
        .flex_col()
        .gap_2()
        .child(render_policy_type_toggle(
            false,
            np.policy_ingress,
            disabled,
            theme,
            callbacks,
        ))
        .child(render_policy_type_toggle(
            true,
            np.policy_egress,
            disabled,
            theme,
            callbacks,
        ))
        .into_any_element();

    div()
        .flex()
        .flex_col()
        .gap_8()
        .child(render_two_col_section(
            "Pod Selector",
            "Select pods in this namespace that this NetworkPolicy applies to. Leave empty to select all pods.",
            theme,
            render_kv_editor_section(
                "pod_selector",
                "Match Labels",
                "Add Label",
                &np.pod_selector,
                inputs,
                disabled,
                theme,
                &callbacks.on_mutate_form,
            ),
        ))
        .child(render_two_col_section(
            "Policy Types",
            "Control whether Ingress and/or Egress traffic isolation is enforced.",
            theme,
            policy_toggles,
        ))
        .into_any_element()
}

fn np_rules_mut(
    np: &mut NetworkPolicyFormValues,
    is_egress: bool,
) -> &mut Vec<NetworkPolicyRuleEntry> {
    if is_egress {
        &mut np.egress_rules
    } else {
        &mut np.ingress_rules
    }
}

#[allow(clippy::too_many_arguments)]
fn render_np_peer_card(
    is_egress: bool,
    dir: &str,
    r_idx: usize,
    p_idx: usize,
    peer: &NetworkPolicyPeerEntry,
    inputs: &HashMap<String, Entity<InputState>>,
    disabled: bool,
    theme: &OrbitTheme,
    callbacks: &EditViewCallbacks,
) -> AnyElement {
    let pod_group = format!("np-{dir}-{r_idx}-p-{p_idx}-pod");
    let ns_group = format!("np-{dir}-{r_idx}-p-{p_idx}-ns");
    let except_group = format!("np-{dir}-{r_idx}-p-{p_idx}-except");
    let peer_body = div()
        .flex()
        .flex_col()
        .gap_3()
        .child(render_kv_editor_section(
            &pod_group,
            "Pod Selector (matchLabels)",
            "Add Label",
            &peer.pod_selector,
            inputs,
            disabled,
            theme,
            &callbacks.on_mutate_form,
        ))
        .child(render_kv_editor_section(
            &ns_group,
            "Namespace Selector (matchLabels)",
            "Add Label",
            &peer.namespace_selector,
            inputs,
            disabled,
            theme,
            &callbacks.on_mutate_form,
        ))
        .child(
            v_form().child(
                field()
                    .label("IP Block CIDR")
                    .child(render_input_or_placeholder(
                        inputs,
                        &format!("nprule:{dir}:{r_idx}:peer:{p_idx}:cidr"),
                        disabled,
                        theme,
                    )),
            ),
        )
        .child(render_string_list_section(
            &except_group,
            "IP Block Except CIDRs",
            "Add Except CIDR",
            &peer.ip_block_except,
            inputs,
            disabled,
            theme,
            &callbacks.on_mutate_form,
        ))
        .into_any_element();

    render_repeatable_item_card(
        format!("Peer #{}", p_idx + 1),
        format!("np-{dir}-r-{r_idx}-peer-rm-{p_idx}"),
        disabled,
        true,
        peer_body,
        theme,
        &callbacks.on_mutate_form,
        move |m| {
            if let EditFormModel::NetworkPolicy(np) = m
                && let Some(r) = np_rules_mut(np, is_egress).get_mut(r_idx)
                && p_idx < r.peers.len()
            {
                r.peers.remove(p_idx);
            }
        },
    )
}

#[allow(clippy::too_many_arguments)]
fn render_np_port_card(
    is_egress: bool,
    dir: &str,
    r_idx: usize,
    k_idx: usize,
    port: &NetworkPolicyPortEntry,
    inputs: &HashMap<String, Entity<InputState>>,
    disabled: bool,
    theme: &OrbitTheme,
    callbacks: &EditViewCallbacks,
) -> AnyElement {
    let port_form = v_form()
        .child(field().label("Protocol").child(render_option_pills(
            &format!("np-{dir}-r-{r_idx}-port-proto-{k_idx}"),
            NP_PROTOCOLS,
            &port.protocol,
            disabled,
            false,
            &callbacks.on_mutate_form,
            move |opt, m| {
                if let EditFormModel::NetworkPolicy(np) = m
                    && let Some(r) = np_rules_mut(np, is_egress).get_mut(r_idx)
                    && let Some(p) = r.ports.get_mut(k_idx)
                {
                    p.protocol = opt.to_string();
                }
            },
        )))
        .child(
            field()
                .label("Port (number or name)")
                .child(render_input_or_placeholder(
                    inputs,
                    &format!("nprule:{dir}:{r_idx}:port:{k_idx}:port"),
                    disabled,
                    theme,
                )),
        )
        .child(
            field()
                .label("End Port (optional range)")
                .child(render_input_or_placeholder(
                    inputs,
                    &format!("nprule:{dir}:{r_idx}:port:{k_idx}:end_port"),
                    disabled,
                    theme,
                )),
        );

    render_repeatable_item_card(
        format!("Port #{}", k_idx + 1),
        format!("np-{dir}-r-{r_idx}-port-rm-{k_idx}"),
        disabled,
        true,
        port_form.into_any_element(),
        theme,
        &callbacks.on_mutate_form,
        move |m| {
            if let EditFormModel::NetworkPolicy(np) = m
                && let Some(r) = np_rules_mut(np, is_egress).get_mut(r_idx)
                && k_idx < r.ports.len()
            {
                r.ports.remove(k_idx);
            }
        },
    )
}

fn render_np_rules_section(
    is_egress: bool,
    rules: &[NetworkPolicyRuleEntry],
    inputs: &HashMap<String, Entity<InputState>>,
    disabled: bool,
    theme: &OrbitTheme,
    callbacks: &EditViewCallbacks,
) -> AnyElement {
    let dir = if is_egress { "eg" } else { "in" };
    let dir_title = if is_egress { "Egress" } else { "Ingress" };
    let peer_heading = if is_egress { "To Peers" } else { "From Peers" };

    let mut rules_el = div().flex().flex_col().gap_4();
    if rules.is_empty() {
        rules_el = rules_el.child(
            apply_text_step(div(), theme.typography.size_xs)
                .text_color(theme.text.muted)
                .child(format!("No {dir_title} rules configured.")),
        );
    } else {
        for (r_idx, rule) in rules.iter().enumerate() {
            let mut peers_el = div().flex().flex_col().gap_2();
            for (p_idx, peer) in rule.peers.iter().enumerate() {
                peers_el = peers_el.child(render_np_peer_card(
                    is_egress, dir, r_idx, p_idx, peer, inputs, disabled, theme, callbacks,
                ));
            }

            let mut ports_el = div().flex().flex_col().gap_2();
            for (k_idx, port) in rule.ports.iter().enumerate() {
                ports_el = ports_el.child(render_np_port_card(
                    is_egress, dir, r_idx, k_idx, port, inputs, disabled, theme, callbacks,
                ));
            }

            let add_peer = Rc::clone(&callbacks.on_mutate_form);
            let add_port = Rc::clone(&callbacks.on_mutate_form);
            let rule_body = div()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text.secondary)
                        .child(peer_heading),
                )
                .child(peers_el)
                .child(
                    Button::new(SharedString::from(format!("np-{dir}-r-{r_idx}-peer-add")))
                        .outline()
                        .small()
                        .disabled(disabled)
                        .on_click(move |_, window, cx| {
                            add_peer(
                                Box::new(move |m| {
                                    if let EditFormModel::NetworkPolicy(np) = m
                                        && let Some(r) = np_rules_mut(np, is_egress).get_mut(r_idx)
                                    {
                                        r.peers.push(NetworkPolicyPeerEntry::default());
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
                                .child("Add Peer"),
                        ),
                )
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text.secondary)
                        .child("Ports"),
                )
                .child(ports_el)
                .child(
                    Button::new(SharedString::from(format!("np-{dir}-r-{r_idx}-port-add")))
                        .outline()
                        .small()
                        .disabled(disabled)
                        .on_click(move |_, window, cx| {
                            add_port(
                                Box::new(move |m| {
                                    if let EditFormModel::NetworkPolicy(np) = m
                                        && let Some(r) = np_rules_mut(np, is_egress).get_mut(r_idx)
                                    {
                                        r.ports.push(NetworkPolicyPortEntry::default());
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
                                .child("Add Port"),
                        ),
                )
                .into_any_element();

            rules_el = rules_el.child(render_repeatable_item_card(
                format!("{dir_title} Rule #{}", r_idx + 1),
                format!("np-{dir}-r-rm-{r_idx}"),
                disabled,
                false,
                rule_body,
                theme,
                &callbacks.on_mutate_form,
                move |m| {
                    if let EditFormModel::NetworkPolicy(np) = m {
                        let target = np_rules_mut(np, is_egress);
                        if r_idx < target.len() {
                            target.remove(r_idx);
                        }
                    }
                },
            ));
        }
    }

    let panel_title = if is_egress {
        "Egress Rules"
    } else {
        "Ingress Rules"
    };
    let add_btn_id = if is_egress {
        "np-egress-rule-add"
    } else {
        "np-ingress-rule-add"
    };
    let add_label = if is_egress {
        "Add Egress Rule"
    } else {
        "Add Ingress Rule"
    };
    let description = if is_egress {
        "Allowed outgoing destinations (peers) and ports for selected pods."
    } else {
        "Allowed incoming sources (peers) and ports for selected pods."
    };

    let container = render_repeatable_list_panel(
        panel_title,
        add_btn_id,
        add_label,
        disabled,
        rules_el.into_any_element(),
        theme,
        &callbacks.on_mutate_form,
        move |m| {
            if let EditFormModel::NetworkPolicy(np) = m {
                np_rules_mut(np, is_egress).push(NetworkPolicyRuleEntry::default());
            }
        },
    );

    render_two_col_section(panel_title, description, theme, container)
}

#[cfg(test)]
#[path = "../tests/edit_policy_quota_webhook.rs"]
mod tests;
