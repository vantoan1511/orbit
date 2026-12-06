use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STANDARD};
use serde_json::{Map, Value};

use super::*;

pub fn decode_secret_utf8(encoded: &str) -> Option<String> {
    let bytes = BASE64_STANDARD.decode(encoded.trim()).ok()?;
    String::from_utf8(bytes).ok()
}

pub fn decode_secret_value(encoded: &str) -> String {
    decode_secret_utf8(encoded).unwrap_or_else(|| encoded.to_string())
}

pub fn encode_secret_value(plain: &str) -> String {
    BASE64_STANDARD.encode(plain.as_bytes())
}

pub(super) fn value_as_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

pub(super) fn map_to_kv_entries(value: Option<&Value>) -> Vec<KeyValueEntry> {
    let Some(map) = value.and_then(Value::as_object) else {
        return Vec::new();
    };
    map.iter()
        .map(|(k, v)| KeyValueEntry {
            key: k.clone(),
            value: value_as_string(v),
        })
        .collect()
}

pub(super) fn kv_entries_to_map(entries: &[KeyValueEntry]) -> Map<String, Value> {
    let mut map = Map::new();
    for entry in entries {
        let key = entry.key.trim();
        if !key.is_empty() {
            map.insert(key.to_string(), Value::String(entry.value.clone()));
        }
    }
    map
}

pub(super) fn set_or_remove_map_field(
    target: &mut Map<String, Value>,
    field: &str,
    map: Map<String, Value>,
) {
    if map.is_empty() {
        target.remove(field);
    } else {
        target.insert(field.to_string(), Value::Object(map));
    }
}

pub(super) fn value_to_string_vec(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn clean_string_vec(items: &[String]) -> Vec<Value> {
    items
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| Value::String(s.to_string()))
        .collect()
}

pub(super) fn ensure_object_mut<'a>(
    parent: &'a mut Map<String, Value>,
    key: &str,
) -> &'a mut Map<String, Value> {
    let needs_init = !matches!(parent.get(key), Some(Value::Object(_)));
    if needs_init {
        parent.insert(key.to_string(), Value::Object(Map::new()));
    }
    match parent.get_mut(key) {
        Some(Value::Object(map)) => map,
        _ => unreachable!("key was just initialized as Value::Object"),
    }
}

pub(super) fn extract_pv_source_summary(spec: Option<&Map<String, Value>>) -> String {
    let Some(spec) = spec else {
        return "Configured volume source".to_string();
    };
    if let Some(hp) = spec.get("hostPath").and_then(Value::as_object) {
        let path = hp.get("path").and_then(Value::as_str).unwrap_or("-");
        let kind = hp.get("type").and_then(Value::as_str).unwrap_or("Any");
        return format!("hostPath: {path} ({kind})");
    }
    if let Some(csi) = spec.get("csi").and_then(Value::as_object) {
        let driver = csi.get("driver").and_then(Value::as_str).unwrap_or("-");
        let handle = csi
            .get("volumeHandle")
            .and_then(Value::as_str)
            .unwrap_or("-");
        return format!("CSI: {driver} / {handle}");
    }
    if let Some(nfs) = spec.get("nfs").and_then(Value::as_object) {
        let server = nfs.get("server").and_then(Value::as_str).unwrap_or("-");
        let path = nfs.get("path").and_then(Value::as_str).unwrap_or("-");
        return format!("NFS: {server}:{path}");
    }
    if let Some(local) = spec.get("local").and_then(Value::as_object) {
        let path = local.get("path").and_then(Value::as_str).unwrap_or("-");
        return format!("local: {path}");
    }
    "Configured volume source".to_string()
}

pub(super) fn extract_pv_claim_ref_summary(spec: Option<&Map<String, Value>>) -> String {
    let Some(claim_ref) = spec
        .and_then(|s| s.get("claimRef"))
        .and_then(Value::as_object)
    else {
        return "-".to_string();
    };
    let Some(name) = claim_ref
        .get("name")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    else {
        return "-".to_string();
    };
    match claim_ref
        .get("namespace")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        Some(ns) => format!("{ns}/{name}"),
        None => name.to_string(),
    }
}

pub(super) fn int_or_default_str(
    map: Option<&Map<String, Value>>,
    key: &str,
    default: &str,
) -> String {
    map.and_then(|m| m.get(key))
        .and_then(|v| {
            v.as_i64()
                .map(|n| n.to_string())
                .or_else(|| v.as_u64().map(|n| n.to_string()))
                .or_else(|| v.as_str().map(ToOwned::to_owned))
        })
        .unwrap_or_else(|| default.to_string())
}

pub(super) fn int_or_empty_str(map: Option<&Map<String, Value>>, key: &str) -> String {
    int_or_default_str(map, key, "")
}

pub(super) fn str_or_default(map: Option<&Map<String, Value>>, key: &str, default: &str) -> String {
    map.and_then(|m| m.get(key))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(default)
        .to_string()
}

pub(super) fn int_or_str_quantity(
    map: Option<&Map<String, Value>>,
    key: &str,
    default: &str,
) -> String {
    map.and_then(|m| m.get(key))
        .map(value_as_string)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| default.to_string())
}

pub(super) fn extract_template_fields(
    template_parent: Option<&Map<String, Value>>,
    default_restart_policy: &str,
) -> (Vec<KeyValueEntry>, Vec<KeyValueEntry>, PodSpecFormValues) {
    let tpl = template_parent
        .and_then(|s| s.get("template"))
        .and_then(Value::as_object);
    let tpl_meta = tpl
        .and_then(|t| t.get("metadata"))
        .and_then(Value::as_object);
    let tpl_spec = tpl.and_then(|t| t.get("spec")).and_then(Value::as_object);
    (
        map_to_kv_entries(tpl_meta.and_then(|m| m.get("labels"))),
        map_to_kv_entries(tpl_meta.and_then(|m| m.get("annotations"))),
        extract_pod_spec_form(tpl_spec, default_restart_policy),
    )
}

pub(super) fn apply_template_fields(
    template_parent: &mut Map<String, Value>,
    pod_labels: &[KeyValueEntry],
    pod_annotations: &[KeyValueEntry],
    pod_spec: &PodSpecFormValues,
) {
    let tpl = ensure_object_mut(template_parent, "template");
    let tpl_meta = ensure_object_mut(tpl, "metadata");
    set_or_remove_map_field(tpl_meta, "labels", kv_entries_to_map(pod_labels));
    set_or_remove_map_field(tpl_meta, "annotations", kv_entries_to_map(pod_annotations));
    let tpl_spec = ensure_object_mut(tpl, "spec");
    apply_pod_spec_form(tpl_spec, pod_spec);
}

pub(super) fn apply_meta_labels_annotations(
    root: &mut Map<String, Value>,
    labels: &[KeyValueEntry],
    annotations: &[KeyValueEntry],
) {
    let meta = ensure_object_mut(root, "metadata");
    set_or_remove_map_field(meta, "labels", kv_entries_to_map(labels));
    set_or_remove_map_field(meta, "annotations", kv_entries_to_map(annotations));
}

pub(super) fn set_int_or_str_quantity(map: &mut Map<String, Value>, key: &str, value: &str) {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        map.remove(key);
    } else if let Ok(num) = trimmed.parse::<u64>() {
        map.insert(key.to_string(), Value::Number(num.into()));
    } else {
        map.insert(key.to_string(), Value::String(trimmed.to_string()));
    }
}

pub(super) fn extract_volume_claim_summaries(spec: Option<&Map<String, Value>>) -> Vec<String> {
    spec.and_then(|s| s.get("volumeClaimTemplates"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_object)
                .map(|pvc| {
                    let name = pvc
                        .get("metadata")
                        .and_then(Value::as_object)
                        .and_then(|m| m.get("name"))
                        .and_then(Value::as_str)
                        .unwrap_or("unnamed");
                    let pvc_spec = pvc.get("spec").and_then(Value::as_object);
                    let storage = pvc_spec
                        .and_then(|s| s.get("resources"))
                        .and_then(|r| r.get("requests"))
                        .and_then(|r| r.get("storage"))
                        .and_then(Value::as_str)
                        .unwrap_or("-");
                    let sc = pvc_spec
                        .and_then(|s| s.get("storageClassName"))
                        .and_then(Value::as_str)
                        .unwrap_or("default");
                    let modes = value_to_string_vec(pvc_spec.and_then(|s| s.get("accessModes")));
                    let modes_str = if modes.is_empty() {
                        "-".to_string()
                    } else {
                        modes.join(", ")
                    };
                    format!("{name}: {storage} ({modes_str}, class: {sc})")
                })
                .collect()
        })
        .unwrap_or_default()
}
