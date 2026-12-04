use serde_json::{Map, Value};

use super::{
    KeyValueEntry, apply_meta_labels_annotations, ensure_object_mut, int_or_default_str,
    int_or_empty_str, is_valid_storage_quantity, map_to_kv_entries, non_empty_str,
    set_or_remove_trimmed_str, set_or_remove_u64_str, value_as_string,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HpaMetricTargetType {
    #[default]
    Utilization,
    AverageValue,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HpaMetricEntry {
    pub resource_name: String,
    pub target_type: HpaMetricTargetType,
    pub target_value: String,
}

impl Default for HpaMetricEntry {
    fn default() -> Self {
        Self {
            resource_name: "cpu".to_string(),
            target_type: HpaMetricTargetType::Utilization,
            target_value: "80".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HpaFormValues {
    pub is_v1: bool,
    pub min_replicas: String,
    pub max_replicas: String,
    pub target_api_version: String,
    pub target_kind: String,
    pub target_name: String,
    pub metrics: Vec<HpaMetricEntry>,
    pub labels: Vec<KeyValueEntry>,
    pub annotations: Vec<KeyValueEntry>,
}

pub(super) fn extract_hpa_form(
    raw_data: &Value,
    meta: Option<&Map<String, Value>>,
    spec: Option<&Map<String, Value>>,
) -> HpaFormValues {
    let is_v1 = raw_data
        .get("apiVersion")
        .and_then(Value::as_str)
        .is_some_and(|v| v == "autoscaling/v1");

    let scale_ref = spec
        .and_then(|s| s.get("scaleTargetRef"))
        .and_then(Value::as_object);

    let mut metrics = Vec::new();
    if is_v1 {
        let cpu_pct = int_or_empty_str(spec, "targetCPUUtilizationPercentage");
        if !cpu_pct.is_empty() {
            metrics.push(HpaMetricEntry {
                resource_name: "cpu".to_string(),
                target_type: HpaMetricTargetType::Utilization,
                target_value: cpu_pct,
            });
        }
    } else if let Some(arr) = spec
        .and_then(|s| s.get("metrics"))
        .and_then(Value::as_array)
    {
        for item in arr {
            let Some(obj) = item.as_object() else {
                continue;
            };
            if obj.get("type").and_then(Value::as_str) != Some("Resource") {
                continue;
            }
            let Some(res) = obj.get("resource").and_then(Value::as_object) else {
                continue;
            };
            let resource_name = non_empty_str(Some(res), "name");
            let Some(target) = res.get("target").and_then(Value::as_object) else {
                continue;
            };
            let target_type_str = non_empty_str(Some(target), "type");
            if target_type_str == "AverageValue"
                || (target_type_str.is_empty() && target.contains_key("averageValue"))
            {
                let target_value = target
                    .get("averageValue")
                    .map(value_as_string)
                    .unwrap_or_default();
                metrics.push(HpaMetricEntry {
                    resource_name,
                    target_type: HpaMetricTargetType::AverageValue,
                    target_value,
                });
            } else {
                let target_value = int_or_empty_str(Some(target), "averageUtilization");
                metrics.push(HpaMetricEntry {
                    resource_name,
                    target_type: HpaMetricTargetType::Utilization,
                    target_value,
                });
            }
        }
    }

    HpaFormValues {
        is_v1,
        min_replicas: int_or_empty_str(spec, "minReplicas"),
        max_replicas: int_or_default_str(spec, "maxReplicas", "1"),
        target_api_version: non_empty_str(scale_ref, "apiVersion"),
        target_kind: non_empty_str(scale_ref, "kind"),
        target_name: non_empty_str(scale_ref, "name"),
        metrics,
        labels: map_to_kv_entries(meta.and_then(|m| m.get("labels"))),
        annotations: map_to_kv_entries(meta.and_then(|m| m.get("annotations"))),
    }
}

pub(super) fn apply_hpa_form(root: &mut Map<String, Value>, hpa: &HpaFormValues) {
    apply_meta_labels_annotations(root, &hpa.labels, &hpa.annotations);
    let spec = ensure_object_mut(root, "spec");

    set_or_remove_u64_str(spec, "minReplicas", &hpa.min_replicas);
    set_or_remove_u64_str(spec, "maxReplicas", &hpa.max_replicas);

    let scale_ref = ensure_object_mut(spec, "scaleTargetRef");
    set_or_remove_trimmed_str(scale_ref, "apiVersion", &hpa.target_api_version);
    set_or_remove_trimmed_str(scale_ref, "kind", &hpa.target_kind);
    set_or_remove_trimmed_str(scale_ref, "name", &hpa.target_name);

    if hpa.is_v1 {
        let cpu_target = hpa
            .metrics
            .iter()
            .find(|m| {
                m.resource_name.trim() == "cpu" && m.target_type == HpaMetricTargetType::Utilization
            })
            .and_then(|m| m.target_value.trim().parse::<u64>().ok());
        match cpu_target {
            Some(pct) => {
                spec.insert(
                    "targetCPUUtilizationPercentage".to_string(),
                    Value::Number(pct.into()),
                );
            }
            None => {
                spec.remove("targetCPUUtilizationPercentage");
            }
        }
        return;
    }

    let preserved_non_resource: Vec<Value> = spec
        .get("metrics")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter(|item| {
                    item.as_object()
                        .and_then(|o| o.get("type"))
                        .and_then(Value::as_str)
                        != Some("Resource")
                })
                .cloned()
                .collect()
        })
        .unwrap_or_default();

    let mut next_metrics: Vec<Value> = hpa
        .metrics
        .iter()
        .filter_map(|m| {
            let res_name = m.resource_name.trim();
            let val = m.target_value.trim();
            if res_name.is_empty() || val.is_empty() {
                return None;
            }
            let mut target = Map::new();
            match m.target_type {
                HpaMetricTargetType::Utilization => {
                    let pct = val.parse::<u64>().ok()?;
                    target.insert("type".to_string(), Value::String("Utilization".to_string()));
                    target.insert("averageUtilization".to_string(), Value::Number(pct.into()));
                }
                HpaMetricTargetType::AverageValue => {
                    target.insert(
                        "type".to_string(),
                        Value::String("AverageValue".to_string()),
                    );
                    target.insert("averageValue".to_string(), Value::String(val.to_string()));
                }
            }
            let mut resource = Map::new();
            resource.insert("name".to_string(), Value::String(res_name.to_string()));
            resource.insert("target".to_string(), Value::Object(target));
            let mut metric = Map::new();
            metric.insert("type".to_string(), Value::String("Resource".to_string()));
            metric.insert("resource".to_string(), Value::Object(resource));
            Some(Value::Object(metric))
        })
        .collect();

    next_metrics.extend(preserved_non_resource);
    if next_metrics.is_empty() {
        spec.remove("metrics");
    } else {
        spec.insert("metrics".to_string(), Value::Array(next_metrics));
    }
}

pub(super) fn validate_hpa_form(hpa: &HpaFormValues) -> Option<String> {
    let max_replicas = match hpa.max_replicas.trim().parse::<u64>() {
        Ok(n) if n >= 1 => n,
        _ => return Some("Max replicas must be a positive integer (>= 1).".to_string()),
    };

    let min_str = hpa.min_replicas.trim();
    if !min_str.is_empty() {
        match min_str.parse::<u64>() {
            Ok(min) if min >= 1 => {
                if min > max_replicas {
                    return Some(format!(
                        "Min replicas ({min}) cannot exceed max replicas ({max_replicas})."
                    ));
                }
            }
            _ => return Some("Min replicas must be a positive integer (>= 1).".to_string()),
        }
    }

    if hpa.target_kind.trim().is_empty() {
        return Some("Scale target kind is required (e.g. Deployment).".to_string());
    }
    if hpa.target_name.trim().is_empty() {
        return Some("Scale target name is required.".to_string());
    }

    for (idx, m) in hpa.metrics.iter().enumerate() {
        let row = idx + 1;
        let res = m.resource_name.trim();
        if !matches!(res, "cpu" | "memory") {
            return Some(format!(
                "Metric #{row}: resource '{res}' must be 'cpu' or 'memory'."
            ));
        }
        if hpa.is_v1 && (res != "cpu" || m.target_type != HpaMetricTargetType::Utilization) {
            return Some(format!(
                "Metric #{row}: autoscaling/v1 only supports CPU Utilization percentage."
            ));
        }
        match m.target_type {
            HpaMetricTargetType::Utilization => {
                if !m
                    .target_value
                    .trim()
                    .parse::<u32>()
                    .is_ok_and(|pct| pct >= 1)
                {
                    return Some(format!(
                        "Metric #{row}: Utilization target '{}' must be a positive integer (>= 1).",
                        m.target_value
                    ));
                }
            }
            HpaMetricTargetType::AverageValue => {
                if !is_valid_storage_quantity(&m.target_value) {
                    return Some(format!(
                        "Metric #{row}: AverageValue target '{}' must be a valid positive Kubernetes quantity (e.g. 500m, 256Mi).",
                        m.target_value
                    ));
                }
            }
        }
    }

    None
}

#[cfg(test)]
#[path = "../../tests/edit_forms_hpa.rs"]
mod tests;
