mod ingress;
mod service;

use std::collections::HashMap;

use gpui::component::input::InputState;
use gpui::{AnyElement, Entity};
use orbit_core::kubernetes::edit_forms::{EditFormModel, KeyValueEntry};

use crate::theme::OrbitTheme;
use crate::views::edit::{EditSessionState, EditViewCallbacks};

pub fn network_kv_vec_mut<'a>(
    model: &'a mut EditFormModel,
    group: &str,
) -> Option<&'a mut Vec<KeyValueEntry>> {
    match (model, group) {
        (EditFormModel::Service(v), "selector") => Some(&mut v.selector),
        (EditFormModel::Service(v), "labels") => Some(&mut v.labels),
        (EditFormModel::Service(v), "annotations") => Some(&mut v.annotations),
        (EditFormModel::Ingress(v), "labels") => Some(&mut v.labels),
        (EditFormModel::Ingress(v), "annotations") => Some(&mut v.annotations),
        _ => None,
    }
}

pub fn network_list_vec_mut<'a>(
    model: &'a mut EditFormModel,
    group: &str,
) -> Option<&'a mut Vec<String>> {
    match (model, group) {
        (EditFormModel::Service(v), "external_ips") => Some(&mut v.external_ips),
        _ => None,
    }
}

pub fn collect_network_input_specs(
    form: &EditFormModel,
    specs: &mut Vec<(String, String, &'static str)>,
) -> bool {
    match form {
        EditFormModel::Service(v) => {
            service::collect_service_input_specs(v, specs);
            true
        }
        EditFormModel::Ingress(v) => {
            ingress::collect_ingress_input_specs(v, specs);
            true
        }
        _ => false,
    }
}

pub fn apply_network_input_value(form: &mut EditFormModel, field_id: &str, value: String) -> bool {
    match form {
        EditFormModel::Service(v) => service::apply_service_input_value(v, field_id, value),
        EditFormModel::Ingress(v) => ingress::apply_ingress_input_value(v, field_id, value),
        _ => false,
    }
}

pub fn render_network_form_body(
    session: &EditSessionState,
    form_model: &EditFormModel,
    inputs: &HashMap<String, Entity<InputState>>,
    disabled: bool,
    theme: &OrbitTheme,
    callbacks: &EditViewCallbacks,
) -> Option<AnyElement> {
    match form_model {
        EditFormModel::Service(svc) => Some(service::render_service_form(
            session.active_sub_tab,
            svc,
            inputs,
            disabled,
            theme,
            callbacks,
        )),
        EditFormModel::Ingress(ing) => Some(ingress::render_ingress_form(
            session.active_sub_tab,
            ing,
            inputs,
            disabled,
            theme,
            callbacks,
        )),
        _ => None,
    }
}

#[cfg(test)]
#[path = "../../tests/edit_network_node_hpa.rs"]
mod tests;
