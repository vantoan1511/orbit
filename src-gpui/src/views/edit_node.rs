use std::collections::HashMap;
use std::rc::Rc;

use gpui::component::{
    Disableable as _,
    form::{field, v_form},
    switch::Switch,
};
use gpui::{AnyElement, Entity, div, prelude::*};
use orbit_core::kubernetes::edit_forms::{
    EditFormModel, KeyValueEntry, NodeFormValues, NodeTaintEntry,
};
use orbit_ui::InputState;

use crate::theme::{OrbitTheme, apply_text_step};
use crate::views::edit::{
    EditFormSubTab, EditSessionState, EditViewCallbacks, push_kv_specs,
    render_input_or_placeholder, render_metadata_kv_sections, render_multi_sub_tab_bar,
    render_option_pills, render_readonly_fields, render_repeatable_item_card,
    render_repeatable_list_panel, render_two_col_section,
};

const NODE_TAINT_EFFECTS: &[&str] = &["NoSchedule", "PreferNoSchedule", "NoExecute"];

pub fn node_kv_vec_mut<'a>(
    model: &'a mut EditFormModel,
    group: &str,
) -> Option<&'a mut Vec<KeyValueEntry>> {
    match (model, group) {
        (EditFormModel::Node(v), "labels") => Some(&mut v.labels),
        (EditFormModel::Node(v), "annotations") => Some(&mut v.annotations),
        _ => None,
    }
}

pub fn collect_node_input_specs(
    form: &EditFormModel,
    specs: &mut Vec<(String, String, &'static str)>,
) -> bool {
    let EditFormModel::Node(v) = form else {
        return false;
    };
    for (idx, taint) in v.taints.iter().enumerate() {
        specs.push((
            format!("nodetaint:{idx}:key"),
            taint.key.clone(),
            "e.g. dedicated",
        ));
        specs.push((
            format!("nodetaint:{idx}:value"),
            taint.value.clone(),
            "e.g. gpu (optional)",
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

pub fn apply_node_input_value(form: &mut EditFormModel, field_id: &str, value: String) -> bool {
    let EditFormModel::Node(v) = form else {
        return false;
    };
    if let Some(rest) = field_id.strip_prefix("nodetaint:") {
        let mut parts = rest.split(':');
        if let (Some(idx), Some(field)) = (
            parts.next().and_then(|s| s.parse::<usize>().ok()),
            parts.next(),
        ) && let Some(taint) = v.taints.get_mut(idx)
        {
            match field {
                "key" => taint.key = value,
                "value" => taint.value = value,
                _ => return false,
            }
            return true;
        }
    }
    false
}

pub fn render_node_form_body(
    session: &EditSessionState,
    form_model: &EditFormModel,
    inputs: &HashMap<String, Entity<InputState>>,
    disabled: bool,
    theme: &OrbitTheme,
    callbacks: &EditViewCallbacks,
) -> Option<AnyElement> {
    let EditFormModel::Node(node) = form_model else {
        return None;
    };

    let tabs = [
        (EditFormSubTab::General, "General"),
        (EditFormSubTab::Taints, "Taints"),
        (EditFormSubTab::Metadata, "Metadata"),
    ];
    let active = if tabs.iter().any(|(t, _)| *t == session.active_sub_tab) {
        session.active_sub_tab
    } else {
        EditFormSubTab::General
    };

    let tab_bar = render_multi_sub_tab_bar(
        "node-subtab",
        active,
        &tabs,
        theme,
        &callbacks.on_select_sub_tab,
    );

    let body = match active {
        EditFormSubTab::General => render_node_general(node, disabled, theme, callbacks),
        EditFormSubTab::Taints => render_node_taints(node, inputs, disabled, theme, callbacks),
        EditFormSubTab::Metadata => render_metadata_kv_sections(
            &node.labels,
            &node.annotations,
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

fn render_node_general(
    node: &NodeFormValues,
    disabled: bool,
    theme: &OrbitTheme,
    callbacks: &EditViewCallbacks,
) -> AnyElement {
    let scheduling_form = v_form()
        .child(
            field().label("Unschedulable (Cordon)").child(
                Switch::new("node-unschedulable-switch")
                    .checked(node.unschedulable)
                    .disabled(disabled)
                    .on_click({
                        let mutate = Rc::clone(&callbacks.on_mutate_form);
                        move |checked, window, cx| {
                            let val = *checked;
                            mutate(
                                Box::new(move |m| {
                                    if let EditFormModel::Node(n) = m {
                                        n.unschedulable = val;
                                    }
                                }),
                                false,
                                window,
                                cx,
                            );
                        }
                    }),
            ),
        )
        .into_any_element();

    div()
        .flex()
        .flex_col()
        .gap_8()
        .child(render_two_col_section(
            "Node Identity (Read-Only)",
            "Cluster-assigned node name and pod network CIDR.",
            theme,
            render_readonly_fields(
                &[("Node Name", &node.name), ("Pod CIDR", &node.pod_cidr)],
                theme,
            ),
        ))
        .child(render_two_col_section(
            "Scheduling",
            "Cordoning a node prevents new pods from being scheduled onto it.",
            theme,
            scheduling_form,
        ))
        .into_any_element()
}

fn render_node_taints(
    node: &NodeFormValues,
    inputs: &HashMap<String, Entity<InputState>>,
    disabled: bool,
    theme: &OrbitTheme,
    callbacks: &EditViewCallbacks,
) -> AnyElement {
    let mut rows = div().flex().flex_col().gap_3();

    if node.taints.is_empty() {
        rows = rows.child(
            apply_text_step(div(), theme.typography.size_xs)
                .text_color(theme.text.muted)
                .child("No taints configured."),
        );
    } else {
        for (idx, taint) in node.taints.iter().enumerate() {
            let taint_form = v_form()
                .child(
                    field()
                        .label("Key")
                        .required(true)
                        .child(render_input_or_placeholder(
                            inputs,
                            &format!("nodetaint:{idx}:key"),
                            disabled,
                            theme,
                        )),
                )
                .child(field().label("Value").child(render_input_or_placeholder(
                    inputs,
                    &format!("nodetaint:{idx}:value"),
                    disabled,
                    theme,
                )))
                .child(field().label("Effect").child(render_option_pills(
                    &format!("nodetaint-effect-{idx}"),
                    NODE_TAINT_EFFECTS,
                    &taint.effect,
                    disabled,
                    false,
                    &callbacks.on_mutate_form,
                    move |opt, m| {
                        if let EditFormModel::Node(n) = m
                            && let Some(t) = n.taints.get_mut(idx)
                        {
                            t.effect = opt.to_string();
                        }
                    },
                )));

            rows = rows.child(render_repeatable_item_card(
                format!("Taint #{}", idx + 1),
                format!("nodetaint-remove-{idx}"),
                disabled,
                false,
                taint_form.into_any_element(),
                theme,
                &callbacks.on_mutate_form,
                move |m| {
                    if let EditFormModel::Node(n) = m
                        && idx < n.taints.len()
                    {
                        n.taints.remove(idx);
                    }
                },
            ));
        }
    }

    let container = render_repeatable_list_panel(
        "Node Taints",
        "nodetaint-add-btn",
        "Add Taint",
        disabled,
        rows.into_any_element(),
        theme,
        &callbacks.on_mutate_form,
        |m| {
            if let EditFormModel::Node(n) = m {
                n.taints.push(NodeTaintEntry::default());
            }
        },
    );

    render_two_col_section(
        "Taints",
        "Repel pods that do not declare matching tolerations.",
        theme,
        container,
    )
}
