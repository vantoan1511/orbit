use std::collections::HashMap;

use gpui::component::{
    form::{field, v_form},
    input::InputState,
};
use gpui::{AnyElement, Entity, div, prelude::*};
use orbit_core::kubernetes::edit_forms::{
    EditFormModel, LIMIT_RANGE_TYPES, LimitRangeFormValues, LimitRangeItemEntry,
};

use crate::theme::{OrbitTheme, apply_text_step};
use crate::views::edit::{
    EditFormSubTab, EditViewCallbacks, push_kv_specs, render_kv_editor_section,
    render_metadata_kv_sections, render_multi_sub_tab_bar, render_option_pills,
    render_repeatable_item_card, render_repeatable_list_panel, render_two_col_section,
};

pub(super) fn collect_limit_range_input_specs(
    lr: &LimitRangeFormValues,
    specs: &mut Vec<(String, String, &'static str)>,
) {
    for (idx, item) in lr.limits.iter().enumerate() {
        push_kv_specs(
            specs,
            &format!("lr-{idx}-default"),
            &item.default,
            "e.g. cpu, memory",
            "e.g. 500m, 512Mi",
        );
        push_kv_specs(
            specs,
            &format!("lr-{idx}-default_request"),
            &item.default_request,
            "e.g. cpu, memory",
            "e.g. 100m, 128Mi",
        );
        push_kv_specs(
            specs,
            &format!("lr-{idx}-min"),
            &item.min,
            "e.g. cpu, memory, storage",
            "e.g. 50m, 1Gi",
        );
        push_kv_specs(
            specs,
            &format!("lr-{idx}-max"),
            &item.max,
            "e.g. cpu, memory, storage",
            "e.g. 2, 4Gi, 100Gi",
        );
        push_kv_specs(
            specs,
            &format!("lr-{idx}-ratio"),
            &item.max_limit_request_ratio,
            "e.g. cpu, memory",
            "e.g. 4",
        );
    }
    push_kv_specs(specs, "labels", &lr.labels, "Label key", "Label value");
    push_kv_specs(
        specs,
        "annotations",
        &lr.annotations,
        "Annotation key",
        "Annotation value",
    );
}

pub(super) fn render_limit_range_form(
    active_sub_tab: EditFormSubTab,
    lr: &LimitRangeFormValues,
    inputs: &HashMap<String, Entity<InputState>>,
    disabled: bool,
    theme: &OrbitTheme,
    callbacks: &EditViewCallbacks,
) -> AnyElement {
    let tabs = [
        (EditFormSubTab::Limits, "Limits"),
        (EditFormSubTab::Metadata, "Metadata"),
    ];
    let active = if tabs.iter().any(|(t, _)| *t == active_sub_tab) {
        active_sub_tab
    } else {
        EditFormSubTab::Limits
    };

    let tab_bar = render_multi_sub_tab_bar(
        "lr-subtab",
        active,
        &tabs,
        theme,
        &callbacks.on_select_sub_tab,
    );
    let body = match active {
        EditFormSubTab::Limits => render_lr_limits(lr, inputs, disabled, theme, callbacks),
        EditFormSubTab::Metadata => render_metadata_kv_sections(
            &lr.labels,
            &lr.annotations,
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

fn render_lr_limits(
    lr: &LimitRangeFormValues,
    inputs: &HashMap<String, Entity<InputState>>,
    disabled: bool,
    theme: &OrbitTheme,
    callbacks: &EditViewCallbacks,
) -> AnyElement {
    let mut rows = div().flex().flex_col().gap_4();

    if lr.limits.is_empty() {
        rows = rows.child(
            apply_text_step(div(), theme.typography.size_xs)
                .text_color(theme.text.muted)
                .child("No limit items configured."),
        );
    } else {
        for (idx, item) in lr.limits.iter().enumerate() {
            let item_body = div()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    v_form().child(field().label("Resource Type").child(render_option_pills(
                        &format!("lr-type-{idx}"),
                        LIMIT_RANGE_TYPES,
                        &item.limit_type,
                        disabled,
                        false,
                        &callbacks.on_mutate_form,
                        move |opt, m| {
                            if let EditFormModel::LimitRange(v) = m
                                && let Some(entry) = v.limits.get_mut(idx)
                            {
                                entry.limit_type = opt.to_string();
                            }
                        },
                    ))),
                )
                .child(render_kv_editor_section(
                    &format!("lr-{idx}-default"),
                    "Default Limits",
                    "Add Default",
                    &item.default,
                    inputs,
                    disabled,
                    theme,
                    &callbacks.on_mutate_form,
                ))
                .child(render_kv_editor_section(
                    &format!("lr-{idx}-default_request"),
                    "Default Requests",
                    "Add Default Request",
                    &item.default_request,
                    inputs,
                    disabled,
                    theme,
                    &callbacks.on_mutate_form,
                ))
                .child(render_kv_editor_section(
                    &format!("lr-{idx}-min"),
                    "Minimum Constraints",
                    "Add Min",
                    &item.min,
                    inputs,
                    disabled,
                    theme,
                    &callbacks.on_mutate_form,
                ))
                .child(render_kv_editor_section(
                    &format!("lr-{idx}-max"),
                    "Maximum Constraints",
                    "Add Max",
                    &item.max,
                    inputs,
                    disabled,
                    theme,
                    &callbacks.on_mutate_form,
                ))
                .child(render_kv_editor_section(
                    &format!("lr-{idx}-ratio"),
                    "Max Limit/Request Ratio",
                    "Add Ratio",
                    &item.max_limit_request_ratio,
                    inputs,
                    disabled,
                    theme,
                    &callbacks.on_mutate_form,
                ))
                .into_any_element();

            rows = rows.child(render_repeatable_item_card(
                format!("Limit #{} ({})", idx + 1, item.limit_type),
                format!("lr-item-remove-{idx}"),
                disabled,
                false,
                item_body,
                theme,
                &callbacks.on_mutate_form,
                move |m| {
                    if let EditFormModel::LimitRange(v) = m
                        && idx < v.limits.len()
                    {
                        v.limits.remove(idx);
                    }
                },
            ));
        }
    }

    let container = render_repeatable_list_panel(
        "Limit Constraints",
        "lr-item-add-btn",
        "Add Limit Item",
        disabled,
        rows.into_any_element(),
        theme,
        &callbacks.on_mutate_form,
        |m| {
            if let EditFormModel::LimitRange(v) = m {
                v.limits.push(LimitRangeItemEntry::default());
            }
        },
    );

    render_two_col_section(
        "LimitRange Rules",
        "Default, minimum, and maximum resource constraints applied per Container, Pod, or PVC.",
        theme,
        container,
    )
}
