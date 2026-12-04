use std::collections::HashMap;

use gpui::component::{
    form::{field, v_form},
    input::InputState,
};
use gpui::{AnyElement, Entity, div, prelude::*, px};
use lucide_icons::Icon;
use orbit_core::kubernetes::edit_forms::{
    EditFormModel, HpaFormValues, HpaMetricEntry, HpaMetricTargetType, KeyValueEntry,
};

use crate::icons::render_icon;
use crate::theme::{OrbitTheme, apply_text_step};
use crate::views::edit::{
    EditFormSubTab, EditSessionState, EditViewCallbacks, push_kv_specs,
    render_input_or_placeholder, render_metadata_kv_sections, render_multi_sub_tab_bar,
    render_option_pills, render_repeatable_item_card, render_repeatable_list_panel,
    render_two_col_section,
};

const HPA_RESOURCES: &[&str] = &["cpu", "memory"];
const HPA_TARGET_TYPES: &[&str] = &["Utilization", "AverageValue"];

pub fn hpa_kv_vec_mut<'a>(
    model: &'a mut EditFormModel,
    group: &str,
) -> Option<&'a mut Vec<KeyValueEntry>> {
    match (model, group) {
        (EditFormModel::HorizontalPodAutoscaler(v), "labels") => Some(&mut v.labels),
        (EditFormModel::HorizontalPodAutoscaler(v), "annotations") => Some(&mut v.annotations),
        _ => None,
    }
}

pub fn collect_hpa_input_specs(
    form: &EditFormModel,
    specs: &mut Vec<(String, String, &'static str)>,
) -> bool {
    let EditFormModel::HorizontalPodAutoscaler(v) = form else {
        return false;
    };
    specs.push((
        "hpa:min_replicas".to_string(),
        v.min_replicas.clone(),
        "1 (optional)",
    ));
    specs.push(("hpa:max_replicas".to_string(), v.max_replicas.clone(), "10"));
    specs.push((
        "hpa:target_api_version".to_string(),
        v.target_api_version.clone(),
        "apps/v1",
    ));
    specs.push((
        "hpa:target_kind".to_string(),
        v.target_kind.clone(),
        "Deployment",
    ));
    specs.push((
        "hpa:target_name".to_string(),
        v.target_name.clone(),
        "Workload name",
    ));
    for (idx, metric) in v.metrics.iter().enumerate() {
        let placeholder = match metric.target_type {
            HpaMetricTargetType::Utilization => "e.g. 80 (%)",
            HpaMetricTargetType::AverageValue => "e.g. 500m or 256Mi",
        };
        specs.push((
            format!("hpametric:{idx}:target_value"),
            metric.target_value.clone(),
            placeholder,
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
    true
}

pub fn apply_hpa_input_value(form: &mut EditFormModel, field_id: &str, value: String) -> bool {
    let EditFormModel::HorizontalPodAutoscaler(v) = form else {
        return false;
    };
    match field_id {
        "hpa:min_replicas" => {
            v.min_replicas = value;
            return true;
        }
        "hpa:max_replicas" => {
            v.max_replicas = value;
            return true;
        }
        "hpa:target_api_version" => {
            v.target_api_version = value;
            return true;
        }
        "hpa:target_kind" => {
            v.target_kind = value;
            return true;
        }
        "hpa:target_name" => {
            v.target_name = value;
            return true;
        }
        _ => {}
    }
    if let Some(rest) = field_id.strip_prefix("hpametric:") {
        let mut parts = rest.split(':');
        if let (Some(idx), Some("target_value")) = (
            parts.next().and_then(|s| s.parse::<usize>().ok()),
            parts.next(),
        ) && let Some(metric) = v.metrics.get_mut(idx)
        {
            metric.target_value = value;
            return true;
        }
    }
    false
}

pub fn render_hpa_form_body(
    session: &EditSessionState,
    form_model: &EditFormModel,
    inputs: &HashMap<String, Entity<InputState>>,
    disabled: bool,
    theme: &OrbitTheme,
    callbacks: &EditViewCallbacks,
) -> Option<AnyElement> {
    let EditFormModel::HorizontalPodAutoscaler(hpa) = form_model else {
        return None;
    };

    let tabs = [
        (EditFormSubTab::General, "General"),
        (EditFormSubTab::Metrics, "Metrics"),
        (EditFormSubTab::Metadata, "Metadata"),
    ];
    let active = if tabs.iter().any(|(t, _)| *t == session.active_sub_tab) {
        session.active_sub_tab
    } else {
        EditFormSubTab::General
    };

    let tab_bar = render_multi_sub_tab_bar(
        "hpa-subtab",
        active,
        &tabs,
        theme,
        &callbacks.on_select_sub_tab,
    );
    let body = match active {
        EditFormSubTab::General => render_hpa_general(inputs, disabled, theme),
        EditFormSubTab::Metrics => render_hpa_metrics(hpa, inputs, disabled, theme, callbacks),
        EditFormSubTab::Metadata => render_metadata_kv_sections(
            &hpa.labels,
            &hpa.annotations,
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

fn render_hpa_general(
    inputs: &HashMap<String, Entity<InputState>>,
    disabled: bool,
    theme: &OrbitTheme,
) -> AnyElement {
    let replicas_form = v_form()
        .child(
            field()
                .label("Min Replicas")
                .child(render_input_or_placeholder(
                    inputs,
                    "hpa:min_replicas",
                    disabled,
                    theme,
                )),
        )
        .child(
            field()
                .label("Max Replicas")
                .required(true)
                .child(render_input_or_placeholder(
                    inputs,
                    "hpa:max_replicas",
                    disabled,
                    theme,
                )),
        )
        .into_any_element();

    let target_form = v_form()
        .child(
            field()
                .label("API Version")
                .child(render_input_or_placeholder(
                    inputs,
                    "hpa:target_api_version",
                    disabled,
                    theme,
                )),
        )
        .child(
            field()
                .label("Kind")
                .required(true)
                .child(render_input_or_placeholder(
                    inputs,
                    "hpa:target_kind",
                    disabled,
                    theme,
                )),
        )
        .child(
            field()
                .label("Name")
                .required(true)
                .child(render_input_or_placeholder(
                    inputs,
                    "hpa:target_name",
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
            "Replica Bounds",
            "Minimum and maximum pod replicas maintained by the autoscaler.",
            theme,
            replicas_form,
        ))
        .child(render_two_col_section(
            "Scale Target Reference",
            "Target workload (e.g. Deployment or StatefulSet) scaled by this HPA.",
            theme,
            target_form,
        ))
        .into_any_element()
}

fn render_hpa_metrics(
    hpa: &HpaFormValues,
    inputs: &HashMap<String, Entity<InputState>>,
    disabled: bool,
    theme: &OrbitTheme,
    callbacks: &EditViewCallbacks,
) -> AnyElement {
    let mut rows = div().flex().flex_col().gap_3();

    if hpa.is_v1 {
        rows = rows.child(
            div()
                .w_full()
                .px_3()
                .py_2()
                .rounded(theme.style.radius_control)
                .bg(theme.surface.bg_app)
                .flex()
                .items_center()
                .gap_2()
                .child(render_icon(Icon::Info, px(13.0), theme.text.muted))
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .text_color(theme.text.secondary)
                        .child("autoscaling/v1 supports CPU Utilization percentage (targetCPUUtilizationPercentage)."),
                ),
        );
    }

    if hpa.metrics.is_empty() {
        rows = rows.child(
            apply_text_step(div(), theme.typography.size_xs)
                .text_color(theme.text.muted)
                .child("No resource metrics configured."),
        );
    } else {
        for (idx, metric) in hpa.metrics.iter().enumerate() {
            let target_type_label = match metric.target_type {
                HpaMetricTargetType::Utilization => "Utilization",
                HpaMetricTargetType::AverageValue => "AverageValue",
            };
            let value_label = match metric.target_type {
                HpaMetricTargetType::Utilization => "Target Utilization (%)",
                HpaMetricTargetType::AverageValue => "Target Average Value",
            };

            let mut metric_form = v_form();
            if !hpa.is_v1 {
                metric_form = metric_form
                    .child(field().label("Resource").child(render_option_pills(
                        &format!("hpa-metric-res-{idx}"),
                        HPA_RESOURCES,
                        &metric.resource_name,
                        disabled,
                        false,
                        &callbacks.on_mutate_form,
                        move |opt, m| {
                            if let EditFormModel::HorizontalPodAutoscaler(h) = m
                                && let Some(entry) = h.metrics.get_mut(idx)
                            {
                                entry.resource_name = opt.to_string();
                            }
                        },
                    )))
                    .child(field().label("Target Type").child(render_option_pills(
                        &format!("hpa-metric-type-{idx}"),
                        HPA_TARGET_TYPES,
                        target_type_label,
                        disabled,
                        true,
                        &callbacks.on_mutate_form,
                        move |opt, m| {
                            if let EditFormModel::HorizontalPodAutoscaler(h) = m
                                && let Some(entry) = h.metrics.get_mut(idx)
                            {
                                entry.target_type = if opt == "AverageValue" {
                                    HpaMetricTargetType::AverageValue
                                } else {
                                    HpaMetricTargetType::Utilization
                                };
                            }
                        },
                    )));
            }
            metric_form = metric_form.child(field().label(value_label).required(true).child(
                render_input_or_placeholder(
                    inputs,
                    &format!("hpametric:{idx}:target_value"),
                    disabled,
                    theme,
                ),
            ));

            rows = rows.child(render_repeatable_item_card(
                format!("Metric #{} ({})", idx + 1, metric.resource_name),
                format!("hpametric-remove-{idx}"),
                disabled,
                false,
                metric_form.into_any_element(),
                theme,
                &callbacks.on_mutate_form,
                move |m| {
                    if let EditFormModel::HorizontalPodAutoscaler(h) = m
                        && idx < h.metrics.len()
                    {
                        h.metrics.remove(idx);
                    }
                },
            ));
        }
    }

    let can_add = !hpa.is_v1 || hpa.metrics.is_empty();
    let container = render_repeatable_list_panel(
        "Resource Metrics",
        "hpametric-add-btn",
        "Add Metric",
        disabled || !can_add,
        rows.into_any_element(),
        theme,
        &callbacks.on_mutate_form,
        |m| {
            if let EditFormModel::HorizontalPodAutoscaler(h) = m {
                h.metrics.push(HpaMetricEntry::default());
            }
        },
    );

    render_two_col_section(
        "Scaling Metrics",
        "CPU and memory targets driving horizontal scaling. Non-resource metrics and scaling behavior are preserved.",
        theme,
        container,
    )
}
