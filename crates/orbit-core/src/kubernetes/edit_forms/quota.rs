use std::collections::HashSet;

use serde_json::{Map, Value};

use super::{
    KeyValueEntry, apply_meta_labels_annotations, ensure_object_mut, map_to_kv_entries,
    resolve_storage_multiplier, set_or_remove_map_field, split_storage_quantity, str_or_default,
    value_to_string_vec,
};

fn trimmed_kv_entries_to_map(entries: &[KeyValueEntry]) -> Map<String, Value> {
    let mut map = Map::new();
    for entry in entries {
        let key = entry.key.trim();
        if !key.is_empty() {
            map.insert(
                key.to_string(),
                Value::String(entry.value.trim().to_string()),
            );
        }
    }
    map
}

pub const RESOURCE_QUOTA_SCOPES: &[&str] = &[
    "Terminating",
    "NotTerminating",
    "BestEffort",
    "NotBestEffort",
];

pub const LIMIT_RANGE_TYPES: &[&str] = &["Container", "Pod", "PersistentVolumeClaim"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceQuotaFormValues {
    pub hard: Vec<KeyValueEntry>,
    pub scopes: Vec<String>,
    pub preserved_unknown_scopes: Vec<String>,
    pub labels: Vec<KeyValueEntry>,
    pub annotations: Vec<KeyValueEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LimitRangeItemEntry {
    pub limit_type: String,
    pub default: Vec<KeyValueEntry>,
    pub default_request: Vec<KeyValueEntry>,
    pub min: Vec<KeyValueEntry>,
    pub max: Vec<KeyValueEntry>,
    pub max_limit_request_ratio: Vec<KeyValueEntry>,
}

impl Default for LimitRangeItemEntry {
    fn default() -> Self {
        Self {
            limit_type: "Container".to_string(),
            default: Vec::new(),
            default_request: Vec::new(),
            min: Vec::new(),
            max: Vec::new(),
            max_limit_request_ratio: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LimitRangeFormValues {
    pub limits: Vec<LimitRangeItemEntry>,
    pub labels: Vec<KeyValueEntry>,
    pub annotations: Vec<KeyValueEntry>,
}

pub fn is_valid_k8s_quantity(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') {
        return false;
    }
    let Some((num_str, suffix)) = split_storage_quantity(trimmed) else {
        return false;
    };
    let Ok(num) = num_str.parse::<f64>() else {
        return false;
    };
    num.is_finite() && num >= 0.0 && resolve_storage_multiplier(suffix).is_some()
}

fn validate_quantity_kv_entries(entries: &[KeyValueEntry], context: &str) -> Option<String> {
    let mut seen: HashSet<String> = HashSet::new();
    for (idx, entry) in entries.iter().enumerate() {
        let row = idx + 1;
        let key = entry.key.trim();
        let val = entry.value.trim();
        if key.is_empty() {
            return Some(format!("{context} row #{row}: resource key is required."));
        }
        if !seen.insert(key.to_string()) {
            return Some(format!("{context}: duplicate resource key '{key}'."));
        }
        if !is_valid_k8s_quantity(val) {
            return Some(format!(
                "{context}: resource '{key}' has invalid Kubernetes quantity '{val}' (e.g. 500m, 2, 512Mi, 10Gi)."
            ));
        }
    }
    None
}

pub(super) fn extract_resource_quota_form(
    meta: Option<&Map<String, Value>>,
    spec: Option<&Map<String, Value>>,
) -> ResourceQuotaFormValues {
    let raw_scopes = value_to_string_vec(spec.and_then(|s| s.get("scopes")));
    let mut scopes = Vec::new();
    let mut preserved_unknown_scopes = Vec::new();
    for s in raw_scopes {
        if RESOURCE_QUOTA_SCOPES.contains(&s.as_str()) {
            scopes.push(s);
        } else {
            preserved_unknown_scopes.push(s);
        }
    }

    ResourceQuotaFormValues {
        hard: map_to_kv_entries(spec.and_then(|s| s.get("hard"))),
        scopes,
        preserved_unknown_scopes,
        labels: map_to_kv_entries(meta.and_then(|m| m.get("labels"))),
        annotations: map_to_kv_entries(meta.and_then(|m| m.get("annotations"))),
    }
}

pub(super) fn apply_resource_quota_form(
    root: &mut Map<String, Value>,
    rq: &ResourceQuotaFormValues,
) {
    apply_meta_labels_annotations(root, &rq.labels, &rq.annotations);
    let spec = ensure_object_mut(root, "spec");

    set_or_remove_map_field(spec, "hard", trimmed_kv_entries_to_map(&rq.hard));

    let all_scopes: Vec<Value> = rq
        .scopes
        .iter()
        .chain(rq.preserved_unknown_scopes.iter())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| Value::String(s.to_string()))
        .collect();
    if all_scopes.is_empty() {
        spec.remove("scopes");
    } else {
        spec.insert("scopes".to_string(), Value::Array(all_scopes));
    }
}

pub(super) fn validate_resource_quota_form(rq: &ResourceQuotaFormValues) -> Option<String> {
    validate_quantity_kv_entries(&rq.hard, "Hard quota")
}

pub(super) fn extract_limit_range_form(
    meta: Option<&Map<String, Value>>,
    spec: Option<&Map<String, Value>>,
) -> LimitRangeFormValues {
    let limits = spec
        .and_then(|s| s.get("limits"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_object)
                .map(|item| LimitRangeItemEntry {
                    limit_type: str_or_default(Some(item), "type", "Container"),
                    default: map_to_kv_entries(item.get("default")),
                    default_request: map_to_kv_entries(item.get("defaultRequest")),
                    min: map_to_kv_entries(item.get("min")),
                    max: map_to_kv_entries(item.get("max")),
                    max_limit_request_ratio: map_to_kv_entries(item.get("maxLimitRequestRatio")),
                })
                .collect()
        })
        .unwrap_or_default();

    LimitRangeFormValues {
        limits,
        labels: map_to_kv_entries(meta.and_then(|m| m.get("labels"))),
        annotations: map_to_kv_entries(meta.and_then(|m| m.get("annotations"))),
    }
}

pub(super) fn apply_limit_range_form(root: &mut Map<String, Value>, lr: &LimitRangeFormValues) {
    apply_meta_labels_annotations(root, &lr.labels, &lr.annotations);
    let spec = ensure_object_mut(root, "spec");

    let limits_arr: Vec<Value> = lr
        .limits
        .iter()
        .map(|item| {
            let mut obj = Map::new();
            let lt = if item.limit_type.trim().is_empty() {
                "Container"
            } else {
                item.limit_type.trim()
            };
            obj.insert("type".to_string(), Value::String(lt.to_string()));
            set_or_remove_map_field(
                &mut obj,
                "default",
                trimmed_kv_entries_to_map(&item.default),
            );
            set_or_remove_map_field(
                &mut obj,
                "defaultRequest",
                trimmed_kv_entries_to_map(&item.default_request),
            );
            set_or_remove_map_field(&mut obj, "min", trimmed_kv_entries_to_map(&item.min));
            set_or_remove_map_field(&mut obj, "max", trimmed_kv_entries_to_map(&item.max));
            set_or_remove_map_field(
                &mut obj,
                "maxLimitRequestRatio",
                trimmed_kv_entries_to_map(&item.max_limit_request_ratio),
            );
            Value::Object(obj)
        })
        .collect();

    if limits_arr.is_empty() {
        spec.remove("limits");
    } else {
        spec.insert("limits".to_string(), Value::Array(limits_arr));
    }
}

pub(super) fn validate_limit_range_form(lr: &LimitRangeFormValues) -> Option<String> {
    for (idx, item) in lr.limits.iter().enumerate() {
        let row = idx + 1;
        let lt = item.limit_type.trim();
        if !LIMIT_RANGE_TYPES.contains(&lt) {
            return Some(format!(
                "Limit #{row}: type '{lt}' must be Container, Pod, or PersistentVolumeClaim."
            ));
        }
        if let Some(err) =
            validate_quantity_kv_entries(&item.default, &format!("Limit #{row} default"))
        {
            return Some(err);
        }
        if let Some(err) = validate_quantity_kv_entries(
            &item.default_request,
            &format!("Limit #{row} defaultRequest"),
        ) {
            return Some(err);
        }
        if let Some(err) = validate_quantity_kv_entries(&item.min, &format!("Limit #{row} min")) {
            return Some(err);
        }
        if let Some(err) = validate_quantity_kv_entries(&item.max, &format!("Limit #{row} max")) {
            return Some(err);
        }
        if let Some(err) = validate_quantity_kv_entries(
            &item.max_limit_request_ratio,
            &format!("Limit #{row} maxLimitRequestRatio"),
        ) {
            return Some(err);
        }
    }
    None
}

#[cfg(test)]
#[path = "../../tests/edit_forms_quota.rs"]
mod tests;
