use std::collections::HashMap;
use std::rc::Rc;

use gpui::component::{
    Disableable as _, Sizable as _,
    button::Button,
    form::{field, v_form},
    input::InputState,
};
use gpui::{AnyElement, Entity, FontWeight, SharedString, div, prelude::*, px};
use lucide_icons::Icon;
use orbit_core::kubernetes::edit_forms::{
    EditFormModel, KeyValueEntry, WebhookClientConfigMode, WebhookConfigFormValues, WebhookEntry,
    WebhookRuleEntry,
};

use crate::icons::render_icon;
use crate::theme::{OrbitTheme, apply_text_step};
use crate::views::edit::{
    EditFormSubTab, EditSessionState, EditViewCallbacks, push_kv_specs,
    render_input_or_placeholder, render_kv_editor_section, render_metadata_kv_sections,
    render_multi_sub_tab_bar, render_option_pills, render_repeatable_item_card,
    render_repeatable_list_panel, render_two_col_section,
};

const FAILURE_POLICIES: &[&str] = &["Fail", "Ignore"];
const SIDE_EFFECTS: &[&str] = &["None", "NoneOnDryRun", "Some", "Unknown"];
const MATCH_POLICIES: &[&str] = &["Equivalent", "Exact"];
const CLIENT_MODES: &[&str] = &["Service", "URL"];
const RULE_SCOPES: &[&str] = &["*", "Cluster", "Namespaced"];

fn parse_wh_kv_group(group: &str) -> Option<(usize, &str)> {
    let rest = group.strip_prefix("wh-")?;
    let (idx_str, field) = rest.split_once('-')?;
    let idx = idx_str.parse::<usize>().ok()?;
    Some((idx, field))
}

pub fn webhook_kv_vec_mut<'a>(
    model: &'a mut EditFormModel,
    group: &str,
) -> Option<&'a mut Vec<KeyValueEntry>> {
    let EditFormModel::AdmissionWebhook(cfg) = model else {
        return None;
    };
    match group {
        "labels" => return Some(&mut cfg.labels),
        "annotations" => return Some(&mut cfg.annotations),
        _ => {}
    }
    let (idx, field) = parse_wh_kv_group(group)?;
    let wh = cfg.webhooks.get_mut(idx)?;
    match field {
        "ns" => Some(&mut wh.namespace_selector),
        "obj" => Some(&mut wh.object_selector),
        _ => None,
    }
}

pub fn collect_webhook_input_specs(
    form: &EditFormModel,
    specs: &mut Vec<(String, String, &'static str)>,
) -> bool {
    let EditFormModel::AdmissionWebhook(cfg) = form else {
        return false;
    };
    for (idx, wh) in cfg.webhooks.iter().enumerate() {
        specs.push((
            format!("wh:{idx}:name"),
            wh.name.clone(),
            "e.g. validate.example.com",
        ));
        specs.push((
            format!("wh:{idx}:timeout_seconds"),
            wh.timeout_seconds.clone(),
            "1-30 (default 10)",
        ));
        specs.push((
            format!("wh:{idx}:admission_review_versions"),
            wh.admission_review_versions.clone(),
            "e.g. v1, v1beta1",
        ));
        specs.push((
            format!("wh:{idx}:svc_ns"),
            wh.service_namespace.clone(),
            "Service namespace",
        ));
        specs.push((
            format!("wh:{idx}:svc_name"),
            wh.service_name.clone(),
            "Service name",
        ));
        specs.push((
            format!("wh:{idx}:svc_path"),
            wh.service_path.clone(),
            "e.g. /validate",
        ));
        specs.push((format!("wh:{idx}:svc_port"), wh.service_port.clone(), "443"));
        specs.push((
            format!("wh:{idx}:url"),
            wh.url.clone(),
            "https://webhook.example.com/validate",
        ));
        push_kv_specs(
            specs,
            &format!("wh-{idx}-ns"),
            &wh.namespace_selector,
            "Label key",
            "Label value",
        );
        push_kv_specs(
            specs,
            &format!("wh-{idx}-obj"),
            &wh.object_selector,
            "Label key",
            "Label value",
        );
        for (r_idx, rule) in wh.rules.iter().enumerate() {
            specs.push((
                format!("whrule:{idx}:{r_idx}:api_groups"),
                rule.api_groups.clone(),
                "e.g. \"\", apps (empty = core)",
            ));
            specs.push((
                format!("whrule:{idx}:{r_idx}:api_versions"),
                rule.api_versions.clone(),
                "e.g. v1",
            ));
            specs.push((
                format!("whrule:{idx}:{r_idx}:operations"),
                rule.operations.clone(),
                "e.g. CREATE, UPDATE",
            ));
            specs.push((
                format!("whrule:{idx}:{r_idx}:resources"),
                rule.resources.clone(),
                "e.g. pods, deployments",
            ));
        }
    }
    push_kv_specs(specs, "labels", &cfg.labels, "Label key", "Label value");
    push_kv_specs(
        specs,
        "annotations",
        &cfg.annotations,
        "Annotation key",
        "Annotation value",
    );
    true
}

pub fn apply_webhook_input_value(form: &mut EditFormModel, field_id: &str, value: String) -> bool {
    let EditFormModel::AdmissionWebhook(cfg) = form else {
        return false;
    };
    if let Some(rest) = field_id.strip_prefix("wh:") {
        let mut parts = rest.split(':');
        if let (Some(idx), Some(field)) = (
            parts.next().and_then(|s| s.parse::<usize>().ok()),
            parts.next(),
        ) && let Some(wh) = cfg.webhooks.get_mut(idx)
        {
            match field {
                "name" => wh.name = value,
                "timeout_seconds" => wh.timeout_seconds = value,
                "admission_review_versions" => wh.admission_review_versions = value,
                "svc_ns" => wh.service_namespace = value,
                "svc_name" => wh.service_name = value,
                "svc_path" => wh.service_path = value,
                "svc_port" => wh.service_port = value,
                "url" => wh.url = value,
                _ => return false,
            }
            return true;
        }
    }
    if let Some(rest) = field_id.strip_prefix("whrule:") {
        let mut parts = rest.split(':');
        if let (Some(idx), Some(r_idx), Some(field)) = (
            parts.next().and_then(|s| s.parse::<usize>().ok()),
            parts.next().and_then(|s| s.parse::<usize>().ok()),
            parts.next(),
        ) && let Some(wh) = cfg.webhooks.get_mut(idx)
            && let Some(rule) = wh.rules.get_mut(r_idx)
        {
            match field {
                "api_groups" => rule.api_groups = value,
                "api_versions" => rule.api_versions = value,
                "operations" => rule.operations = value,
                "resources" => rule.resources = value,
                _ => return false,
            }
            return true;
        }
    }
    false
}

pub fn render_webhook_form_body(
    session: &EditSessionState,
    form_model: &EditFormModel,
    inputs: &HashMap<String, Entity<InputState>>,
    disabled: bool,
    theme: &OrbitTheme,
    callbacks: &EditViewCallbacks,
) -> Option<AnyElement> {
    let EditFormModel::AdmissionWebhook(cfg) = form_model else {
        return None;
    };

    let tabs = [
        (EditFormSubTab::Webhooks, "Webhooks"),
        (EditFormSubTab::Metadata, "Metadata"),
    ];
    let active = if tabs.iter().any(|(t, _)| *t == session.active_sub_tab) {
        session.active_sub_tab
    } else {
        EditFormSubTab::Webhooks
    };

    let tab_bar = render_multi_sub_tab_bar(
        "wh-subtab",
        active,
        &tabs,
        theme,
        &callbacks.on_select_sub_tab,
    );
    let body = match active {
        EditFormSubTab::Webhooks => {
            render_webhooks_section(cfg, inputs, disabled, theme, callbacks)
        }
        EditFormSubTab::Metadata => render_metadata_kv_sections(
            &cfg.labels,
            &cfg.annotations,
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

fn render_webhook_client_config(
    idx: usize,
    wh: &WebhookEntry,
    inputs: &HashMap<String, Entity<InputState>>,
    disabled: bool,
    theme: &OrbitTheme,
    callbacks: &EditViewCallbacks,
) -> AnyElement {
    let active_mode = match wh.client_mode {
        WebhookClientConfigMode::Service => "Service",
        WebhookClientConfigMode::Url => "URL",
    };

    let mut form = v_form().child(
        field()
            .label("Client Config Mode")
            .child(render_option_pills(
                &format!("wh-client-mode-{idx}"),
                CLIENT_MODES,
                active_mode,
                disabled,
                false,
                &callbacks.on_mutate_form,
                move |opt, m| {
                    if let EditFormModel::AdmissionWebhook(cfg) = m
                        && let Some(entry) = cfg.webhooks.get_mut(idx)
                    {
                        entry.client_mode = if opt == "URL" {
                            WebhookClientConfigMode::Url
                        } else {
                            WebhookClientConfigMode::Service
                        };
                    }
                },
            )),
    );

    match wh.client_mode {
        WebhookClientConfigMode::Service => {
            form = form
                .child(field().label("Service Namespace").required(true).child(
                    render_input_or_placeholder(
                        inputs,
                        &format!("wh:{idx}:svc_ns"),
                        disabled,
                        theme,
                    ),
                ))
                .child(field().label("Service Name").required(true).child(
                    render_input_or_placeholder(
                        inputs,
                        &format!("wh:{idx}:svc_name"),
                        disabled,
                        theme,
                    ),
                ))
                .child(
                    field()
                        .label("Service Path")
                        .child(render_input_or_placeholder(
                            inputs,
                            &format!("wh:{idx}:svc_path"),
                            disabled,
                            theme,
                        )),
                )
                .child(
                    field()
                        .label("Service Port")
                        .child(render_input_or_placeholder(
                            inputs,
                            &format!("wh:{idx}:svc_port"),
                            disabled,
                            theme,
                        )),
                );
        }
        WebhookClientConfigMode::Url => {
            form = form.child(field().label("Webhook URL").required(true).child(
                render_input_or_placeholder(inputs, &format!("wh:{idx}:url"), disabled, theme),
            ));
        }
    }

    form.into_any_element()
}

fn render_webhook_rules(
    idx: usize,
    rules: &[WebhookRuleEntry],
    inputs: &HashMap<String, Entity<InputState>>,
    disabled: bool,
    theme: &OrbitTheme,
    callbacks: &EditViewCallbacks,
) -> AnyElement {
    let mut rules_el = div().flex().flex_col().gap_2();
    for (r_idx, rule) in rules.iter().enumerate() {
        let rule_form =
            v_form()
                .child(field().label("API Groups (comma-separated)").child(
                    render_input_or_placeholder(
                        inputs,
                        &format!("whrule:{idx}:{r_idx}:api_groups"),
                        disabled,
                        theme,
                    ),
                ))
                .child(field().label("API Versions (comma-separated)").child(
                    render_input_or_placeholder(
                        inputs,
                        &format!("whrule:{idx}:{r_idx}:api_versions"),
                        disabled,
                        theme,
                    ),
                ))
                .child(field().label("Operations (comma-separated)").child(
                    render_input_or_placeholder(
                        inputs,
                        &format!("whrule:{idx}:{r_idx}:operations"),
                        disabled,
                        theme,
                    ),
                ))
                .child(field().label("Resources (comma-separated)").child(
                    render_input_or_placeholder(
                        inputs,
                        &format!("whrule:{idx}:{r_idx}:resources"),
                        disabled,
                        theme,
                    ),
                ))
                .child(field().label("Scope").child(render_option_pills(
                    &format!("wh-rule-scope-{idx}-{r_idx}"),
                    RULE_SCOPES,
                    &rule.scope,
                    disabled,
                    false,
                    &callbacks.on_mutate_form,
                    move |opt, m| {
                        if let EditFormModel::AdmissionWebhook(cfg) = m
                            && let Some(wh) = cfg.webhooks.get_mut(idx)
                            && let Some(r) = wh.rules.get_mut(r_idx)
                        {
                            r.scope = opt.to_string();
                        }
                    },
                )));

        rules_el = rules_el.child(render_repeatable_item_card(
            format!("Rule #{}", r_idx + 1),
            format!("wh-{idx}-rule-rm-{r_idx}"),
            disabled,
            true,
            rule_form.into_any_element(),
            theme,
            &callbacks.on_mutate_form,
            move |m| {
                if let EditFormModel::AdmissionWebhook(cfg) = m
                    && let Some(wh) = cfg.webhooks.get_mut(idx)
                    && r_idx < wh.rules.len()
                {
                    wh.rules.remove(r_idx);
                }
            },
        ));
    }

    let add_rule = Rc::clone(&callbacks.on_mutate_form);
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            apply_text_step(div(), theme.typography.size_xs)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text.secondary)
                .child("Matching Rules"),
        )
        .child(rules_el)
        .child(
            Button::new(SharedString::from(format!("wh-{idx}-rule-add")))
                .outline()
                .small()
                .disabled(disabled)
                .on_click(move |_, window, cx| {
                    add_rule(
                        Box::new(move |m| {
                            if let EditFormModel::AdmissionWebhook(cfg) = m
                                && let Some(wh) = cfg.webhooks.get_mut(idx)
                            {
                                wh.rules.push(WebhookRuleEntry::default());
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
                        .child("Add Rule"),
                ),
        )
        .into_any_element()
}

fn render_webhooks_section(
    cfg: &WebhookConfigFormValues,
    inputs: &HashMap<String, Entity<InputState>>,
    disabled: bool,
    theme: &OrbitTheme,
    callbacks: &EditViewCallbacks,
) -> AnyElement {
    let mut rows = div().flex().flex_col().gap_4();

    if cfg.webhooks.is_empty() {
        rows = rows.child(
            apply_text_step(div(), theme.typography.size_xs)
                .text_color(theme.text.muted)
                .child("No webhooks configured."),
        );
    } else {
        for (idx, wh) in cfg.webhooks.iter().enumerate() {
            let core_form = v_form()
                .child(field().label("Webhook Name").required(true).child(
                    render_input_or_placeholder(inputs, &format!("wh:{idx}:name"), disabled, theme),
                ))
                .child(field().label("Failure Policy").child(render_option_pills(
                    &format!("wh-failure-{idx}"),
                    FAILURE_POLICIES,
                    &wh.failure_policy,
                    disabled,
                    false,
                    &callbacks.on_mutate_form,
                    move |opt, m| {
                        if let EditFormModel::AdmissionWebhook(c) = m
                            && let Some(entry) = c.webhooks.get_mut(idx)
                        {
                            entry.failure_policy = opt.to_string();
                        }
                    },
                )))
                .child(field().label("Side Effects").child(render_option_pills(
                    &format!("wh-side-effects-{idx}"),
                    SIDE_EFFECTS,
                    &wh.side_effects,
                    disabled,
                    false,
                    &callbacks.on_mutate_form,
                    move |opt, m| {
                        if let EditFormModel::AdmissionWebhook(c) = m
                            && let Some(entry) = c.webhooks.get_mut(idx)
                        {
                            entry.side_effects = opt.to_string();
                        }
                    },
                )))
                .child(
                    field()
                        .label("Timeout Seconds (1-30)")
                        .child(render_input_or_placeholder(
                            inputs,
                            &format!("wh:{idx}:timeout_seconds"),
                            disabled,
                            theme,
                        )),
                )
                .child(field().label("Match Policy").child(render_option_pills(
                    &format!("wh-match-policy-{idx}"),
                    MATCH_POLICIES,
                    &wh.match_policy,
                    disabled,
                    false,
                    &callbacks.on_mutate_form,
                    move |opt, m| {
                        if let EditFormModel::AdmissionWebhook(c) = m
                            && let Some(entry) = c.webhooks.get_mut(idx)
                        {
                            entry.match_policy = opt.to_string();
                        }
                    },
                )))
                .child(
                    field()
                        .label("Admission Review Versions (comma-separated)")
                        .child(render_input_or_placeholder(
                            inputs,
                            &format!("wh:{idx}:admission_review_versions"),
                            disabled,
                            theme,
                        )),
                );

            let wh_body = div()
                .flex()
                .flex_col()
                .gap_4()
                .child(core_form)
                .child(render_webhook_client_config(
                    idx, wh, inputs, disabled, theme, callbacks,
                ))
                .child(render_kv_editor_section(
                    &format!("wh-{idx}-ns"),
                    "Namespace Selector (matchLabels)",
                    "Add Label",
                    &wh.namespace_selector,
                    inputs,
                    disabled,
                    theme,
                    &callbacks.on_mutate_form,
                ))
                .child(render_kv_editor_section(
                    &format!("wh-{idx}-obj"),
                    "Object Selector (matchLabels)",
                    "Add Label",
                    &wh.object_selector,
                    inputs,
                    disabled,
                    theme,
                    &callbacks.on_mutate_form,
                ))
                .child(render_webhook_rules(
                    idx, &wh.rules, inputs, disabled, theme, callbacks,
                ))
                .into_any_element();

            let title = if wh.name.trim().is_empty() {
                format!("Webhook #{}", idx + 1)
            } else {
                format!("Webhook #{} ({})", idx + 1, wh.name)
            };

            rows = rows.child(render_repeatable_item_card(
                title,
                format!("wh-remove-{idx}"),
                disabled,
                false,
                wh_body,
                theme,
                &callbacks.on_mutate_form,
                move |m| {
                    if let EditFormModel::AdmissionWebhook(c) = m
                        && idx < c.webhooks.len()
                    {
                        c.webhooks.remove(idx);
                    }
                },
            ));
        }
    }

    let container = render_repeatable_list_panel(
        "Admission Webhooks",
        "wh-add-btn",
        "Add Webhook",
        disabled,
        rows.into_any_element(),
        theme,
        &callbacks.on_mutate_form,
        |m| {
            if let EditFormModel::AdmissionWebhook(c) = m {
                c.webhooks.push(WebhookEntry::default());
            }
        },
    );

    render_two_col_section(
        "Webhook Entries",
        "Configure admission webhook endpoints, policies, selectors, and rules. Untouched caBundle, reinvocationPolicy, and matchConditions are preserved.",
        theme,
        container,
    )
}
