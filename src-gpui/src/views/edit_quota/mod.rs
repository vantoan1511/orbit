mod limit_range;
mod resource_quota;

use std::collections::HashMap;

use gpui::component::input::InputState;
use gpui::{AnyElement, Entity};
use orbit_core::kubernetes::edit_forms::{EditFormModel, KeyValueEntry};

use crate::theme::OrbitTheme;
use crate::views::edit::{EditSessionState, EditViewCallbacks};

fn parse_lr_kv_group(group: &str) -> Option<(usize, &str)> {
    let rest = group.strip_prefix("lr-")?;
    let (idx_str, field) = rest.split_once('-')?;
    let idx = idx_str.parse::<usize>().ok()?;
    Some((idx, field))
}

pub fn quota_kv_vec_mut<'a>(
    model: &'a mut EditFormModel,
    group: &str,
) -> Option<&'a mut Vec<KeyValueEntry>> {
    match model {
        EditFormModel::ResourceQuota(rq) => match group {
            "hard" => Some(&mut rq.hard),
            "labels" => Some(&mut rq.labels),
            "annotations" => Some(&mut rq.annotations),
            _ => None,
        },
        EditFormModel::LimitRange(lr) => match group {
            "labels" => Some(&mut lr.labels),
            "annotations" => Some(&mut lr.annotations),
            _ => {
                let (idx, field) = parse_lr_kv_group(group)?;
                let item = lr.limits.get_mut(idx)?;
                match field {
                    "default" => Some(&mut item.default),
                    "default_request" => Some(&mut item.default_request),
                    "min" => Some(&mut item.min),
                    "max" => Some(&mut item.max),
                    "ratio" => Some(&mut item.max_limit_request_ratio),
                    _ => None,
                }
            }
        },
        _ => None,
    }
}

pub fn collect_quota_input_specs(
    form: &EditFormModel,
    specs: &mut Vec<(String, String, &'static str)>,
) -> bool {
    match form {
        EditFormModel::ResourceQuota(rq) => {
            resource_quota::collect_resource_quota_input_specs(rq, specs);
            true
        }
        EditFormModel::LimitRange(lr) => {
            limit_range::collect_limit_range_input_specs(lr, specs);
            true
        }
        _ => false,
    }
}

pub fn render_quota_form_body(
    session: &EditSessionState,
    form_model: &EditFormModel,
    inputs: &HashMap<String, Entity<InputState>>,
    disabled: bool,
    theme: &OrbitTheme,
    callbacks: &EditViewCallbacks,
) -> Option<AnyElement> {
    match form_model {
        EditFormModel::ResourceQuota(rq) => Some(resource_quota::render_resource_quota_form(
            session.active_sub_tab,
            rq,
            inputs,
            disabled,
            theme,
            callbacks,
        )),
        EditFormModel::LimitRange(lr) => Some(limit_range::render_limit_range_form(
            session.active_sub_tab,
            lr,
            inputs,
            disabled,
            theme,
            callbacks,
        )),
        _ => None,
    }
}
