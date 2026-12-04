use std::collections::HashSet;

use serde_json::{Map, Value};

use super::{
    KeyValueEntry, apply_meta_labels_annotations, ensure_object_mut, map_to_kv_entries,
    non_empty_str, set_or_remove_bool, str_or_default,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeTaintEntry {
    pub key: String,
    pub value: String,
    pub effect: String,
}

impl Default for NodeTaintEntry {
    fn default() -> Self {
        Self {
            key: String::new(),
            value: String::new(),
            effect: "NoSchedule".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeFormValues {
    pub name: String,
    pub pod_cidr: String,
    pub unschedulable: bool,
    pub taints: Vec<NodeTaintEntry>,
    pub labels: Vec<KeyValueEntry>,
    pub annotations: Vec<KeyValueEntry>,
}

pub(super) fn extract_node_form(
    meta: Option<&Map<String, Value>>,
    spec: Option<&Map<String, Value>>,
) -> NodeFormValues {
    let pod_cidr = {
        let primary = non_empty_str(spec, "podCIDR");
        if !primary.is_empty() {
            primary
        } else {
            spec.and_then(|s| s.get("podCIDRs"))
                .and_then(Value::as_array)
                .and_then(|arr| arr.first())
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        }
    };

    let taints = spec
        .and_then(|s| s.get("taints"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_object)
                .map(|t| NodeTaintEntry {
                    key: non_empty_str(Some(t), "key"),
                    value: non_empty_str(Some(t), "value"),
                    effect: str_or_default(Some(t), "effect", "NoSchedule"),
                })
                .collect()
        })
        .unwrap_or_default();

    NodeFormValues {
        name: non_empty_str(meta, "name"),
        pod_cidr,
        unschedulable: spec
            .and_then(|s| s.get("unschedulable"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        taints,
        labels: map_to_kv_entries(meta.and_then(|m| m.get("labels"))),
        annotations: map_to_kv_entries(meta.and_then(|m| m.get("annotations"))),
    }
}

pub(super) fn apply_node_form(root: &mut Map<String, Value>, node: &NodeFormValues) {
    apply_meta_labels_annotations(root, &node.labels, &node.annotations);
    let spec = ensure_object_mut(root, "spec");
    set_or_remove_bool(spec, "unschedulable", node.unschedulable);

    let taints_arr: Vec<Value> = node
        .taints
        .iter()
        .filter_map(|t| {
            let key = t.key.trim();
            if key.is_empty() {
                return None;
            }
            let mut obj = Map::new();
            obj.insert("key".to_string(), Value::String(key.to_string()));
            let val = t.value.trim();
            if !val.is_empty() {
                obj.insert("value".to_string(), Value::String(val.to_string()));
            }
            let effect = if t.effect.trim().is_empty() {
                "NoSchedule"
            } else {
                t.effect.trim()
            };
            obj.insert("effect".to_string(), Value::String(effect.to_string()));
            Some(Value::Object(obj))
        })
        .collect();

    if taints_arr.is_empty() {
        spec.remove("taints");
    } else {
        spec.insert("taints".to_string(), Value::Array(taints_arr));
    }
}

pub(super) fn validate_node_form(node: &NodeFormValues) -> Option<String> {
    let mut seen: HashSet<(String, String)> = HashSet::new();
    for (idx, taint) in node.taints.iter().enumerate() {
        let row = idx + 1;
        let key = taint.key.trim();
        if key.is_empty() {
            return Some(format!("Taint #{row}: key is required."));
        }
        let effect = taint.effect.trim();
        if !matches!(effect, "NoSchedule" | "PreferNoSchedule" | "NoExecute") {
            return Some(format!(
                "Taint #{row}: effect '{effect}' must be NoSchedule, PreferNoSchedule, or NoExecute."
            ));
        }
        if !seen.insert((key.to_string(), effect.to_string())) {
            return Some(format!(
                "Duplicate taint for key '{key}' with effect '{effect}'."
            ));
        }
    }
    None
}

#[cfg(test)]
#[path = "../../tests/edit_forms_node.rs"]
mod tests;
