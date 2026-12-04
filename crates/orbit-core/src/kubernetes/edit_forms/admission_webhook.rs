use serde_json::{Map, Value};

use super::{
    KeyValueEntry, apply_meta_labels_annotations, ensure_object_mut, int_or_empty_str,
    is_valid_k8s_name, is_valid_port, kv_entries_to_map, map_to_kv_entries, non_empty_str,
    set_or_remove_map_field, set_or_remove_trimmed_str, set_or_remove_u64_str, str_or_default,
    value_to_string_vec,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WebhookClientConfigMode {
    #[default]
    Service,
    Url,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebhookRuleEntry {
    pub api_groups: String,
    pub api_versions: String,
    pub operations: String,
    pub resources: String,
    pub scope: String,
}

impl Default for WebhookRuleEntry {
    fn default() -> Self {
        Self {
            api_groups: String::new(),
            api_versions: "v1".to_string(),
            operations: "CREATE, UPDATE".to_string(),
            resources: "pods".to_string(),
            scope: "*".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebhookEntry {
    pub name: String,
    pub failure_policy: String,
    pub side_effects: String,
    pub timeout_seconds: String,
    pub match_policy: String,
    pub admission_review_versions: String,
    pub client_mode: WebhookClientConfigMode,
    pub service_namespace: String,
    pub service_name: String,
    pub service_path: String,
    pub service_port: String,
    pub url: String,
    pub namespace_selector: Vec<KeyValueEntry>,
    pub object_selector: Vec<KeyValueEntry>,
    pub rules: Vec<WebhookRuleEntry>,
    pub preserved_raw: Option<Map<String, Value>>,
}

impl Default for WebhookEntry {
    fn default() -> Self {
        Self {
            name: String::new(),
            failure_policy: "Fail".to_string(),
            side_effects: "None".to_string(),
            timeout_seconds: "10".to_string(),
            match_policy: "Equivalent".to_string(),
            admission_review_versions: "v1".to_string(),
            client_mode: WebhookClientConfigMode::Service,
            service_namespace: "default".to_string(),
            service_name: String::new(),
            service_path: String::new(),
            service_port: "443".to_string(),
            url: String::new(),
            namespace_selector: Vec::new(),
            object_selector: Vec::new(),
            rules: Vec::new(),
            preserved_raw: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebhookConfigFormValues {
    pub kind: String,
    pub webhooks: Vec<WebhookEntry>,
    pub labels: Vec<KeyValueEntry>,
    pub annotations: Vec<KeyValueEntry>,
}

fn split_csv_non_empty(input: &str) -> Vec<Value> {
    input
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| Value::String(s.to_string()))
        .collect()
}

fn split_api_groups(input: &str) -> Vec<Value> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return vec![Value::String(String::new())];
    }
    input
        .split(',')
        .map(|part| {
            let s = part.trim();
            if s == "\"\"" || s == "''" {
                Value::String(String::new())
            } else {
                Value::String(s.to_string())
            }
        })
        .collect()
}

fn extract_webhook_entry(w: &Map<String, Value>) -> WebhookEntry {
    let cc = w.get("clientConfig").and_then(Value::as_object);
    let svc = cc.and_then(|c| c.get("service")).and_then(Value::as_object);
    let url = non_empty_str(cc, "url");
    let client_mode = if !url.is_empty() {
        WebhookClientConfigMode::Url
    } else {
        WebhookClientConfigMode::Service
    };

    let rules = w
        .get("rules")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_object)
                .map(|r| WebhookRuleEntry {
                    api_groups: value_to_string_vec(r.get("apiGroups")).join(", "),
                    api_versions: value_to_string_vec(r.get("apiVersions")).join(", "),
                    operations: value_to_string_vec(r.get("operations")).join(", "),
                    resources: value_to_string_vec(r.get("resources")).join(", "),
                    scope: str_or_default(Some(r), "scope", "*"),
                })
                .collect()
        })
        .unwrap_or_default();

    WebhookEntry {
        name: non_empty_str(Some(w), "name"),
        failure_policy: str_or_default(Some(w), "failurePolicy", "Fail"),
        side_effects: str_or_default(Some(w), "sideEffects", "None"),
        timeout_seconds: int_or_empty_str(Some(w), "timeoutSeconds"),
        match_policy: str_or_default(Some(w), "matchPolicy", "Equivalent"),
        admission_review_versions: value_to_string_vec(w.get("admissionReviewVersions")).join(", "),
        client_mode,
        service_namespace: non_empty_str(svc, "namespace"),
        service_name: non_empty_str(svc, "name"),
        service_path: non_empty_str(svc, "path"),
        service_port: int_or_empty_str(svc, "port"),
        url,
        namespace_selector: map_to_kv_entries(
            w.get("namespaceSelector")
                .and_then(|s| s.get("matchLabels")),
        ),
        object_selector: map_to_kv_entries(
            w.get("objectSelector").and_then(|s| s.get("matchLabels")),
        ),
        rules,
        preserved_raw: Some(w.clone()),
    }
}

pub(super) fn extract_admission_webhook_form(
    kind: &str,
    raw_data: &Value,
    meta: Option<&Map<String, Value>>,
) -> WebhookConfigFormValues {
    let webhooks = raw_data
        .get("webhooks")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_object)
                .map(extract_webhook_entry)
                .collect()
        })
        .unwrap_or_default();

    WebhookConfigFormValues {
        kind: kind.to_string(),
        webhooks,
        labels: map_to_kv_entries(meta.and_then(|m| m.get("labels"))),
        annotations: map_to_kv_entries(meta.and_then(|m| m.get("annotations"))),
    }
}

fn apply_label_selector_preserving_expressions(
    parent: &mut Map<String, Value>,
    field: &str,
    entries: &[KeyValueEntry],
) {
    let ml = kv_entries_to_map(entries);
    let has_expressions = parent
        .get(field)
        .and_then(Value::as_object)
        .is_some_and(|sel| sel.contains_key("matchExpressions"));

    if ml.is_empty() && !has_expressions {
        parent.remove(field);
    } else {
        let sel = ensure_object_mut(parent, field);
        set_or_remove_map_field(sel, "matchLabels", ml);
    }
}

pub(super) fn apply_admission_webhook_form(
    root: &mut Map<String, Value>,
    cfg: &WebhookConfigFormValues,
) {
    apply_meta_labels_annotations(root, &cfg.labels, &cfg.annotations);

    let webhooks_arr: Vec<Value> = cfg
        .webhooks
        .iter()
        .map(|wh| {
            let mut obj = wh.preserved_raw.clone().unwrap_or_default();
            set_or_remove_trimmed_str(&mut obj, "name", &wh.name);
            set_or_remove_trimmed_str(&mut obj, "failurePolicy", &wh.failure_policy);
            set_or_remove_trimmed_str(&mut obj, "sideEffects", &wh.side_effects);
            set_or_remove_u64_str(&mut obj, "timeoutSeconds", &wh.timeout_seconds);
            set_or_remove_trimmed_str(&mut obj, "matchPolicy", &wh.match_policy);

            let versions = split_csv_non_empty(&wh.admission_review_versions);
            if versions.is_empty() {
                obj.remove("admissionReviewVersions");
            } else {
                obj.insert(
                    "admissionReviewVersions".to_string(),
                    Value::Array(versions),
                );
            }

            let cc = ensure_object_mut(&mut obj, "clientConfig");
            match wh.client_mode {
                WebhookClientConfigMode::Service => {
                    cc.remove("url");
                    let svc = ensure_object_mut(cc, "service");
                    set_or_remove_trimmed_str(svc, "namespace", &wh.service_namespace);
                    set_or_remove_trimmed_str(svc, "name", &wh.service_name);
                    set_or_remove_trimmed_str(svc, "path", &wh.service_path);
                    set_or_remove_u64_str(svc, "port", &wh.service_port);
                }
                WebhookClientConfigMode::Url => {
                    cc.remove("service");
                    set_or_remove_trimmed_str(cc, "url", &wh.url);
                }
            }

            apply_label_selector_preserving_expressions(
                &mut obj,
                "namespaceSelector",
                &wh.namespace_selector,
            );
            apply_label_selector_preserving_expressions(
                &mut obj,
                "objectSelector",
                &wh.object_selector,
            );

            let rules_arr: Vec<Value> = wh
                .rules
                .iter()
                .map(|r| {
                    let mut r_obj = Map::new();
                    r_obj.insert(
                        "apiGroups".to_string(),
                        Value::Array(split_api_groups(&r.api_groups)),
                    );
                    let versions = split_csv_non_empty(&r.api_versions);
                    if !versions.is_empty() {
                        r_obj.insert("apiVersions".to_string(), Value::Array(versions));
                    }
                    let ops = split_csv_non_empty(&r.operations);
                    if !ops.is_empty() {
                        r_obj.insert("operations".to_string(), Value::Array(ops));
                    }
                    let resources = split_csv_non_empty(&r.resources);
                    if !resources.is_empty() {
                        r_obj.insert("resources".to_string(), Value::Array(resources));
                    }
                    let scope = if r.scope.trim().is_empty() {
                        "*"
                    } else {
                        r.scope.trim()
                    };
                    r_obj.insert("scope".to_string(), Value::String(scope.to_string()));
                    Value::Object(r_obj)
                })
                .collect();

            if rules_arr.is_empty() {
                obj.remove("rules");
            } else {
                obj.insert("rules".to_string(), Value::Array(rules_arr));
            }

            Value::Object(obj)
        })
        .collect();

    if webhooks_arr.is_empty() {
        root.remove("webhooks");
    } else {
        root.insert("webhooks".to_string(), Value::Array(webhooks_arr));
    }
}

pub(super) fn validate_admission_webhook_form(cfg: &WebhookConfigFormValues) -> Option<String> {
    for (idx, wh) in cfg.webhooks.iter().enumerate() {
        let num = idx + 1;
        let name = wh.name.trim();
        if name.is_empty() || !is_valid_k8s_name(name) {
            return Some(format!(
                "Webhook #{num}: name '{name}' must be a valid DNS-like webhook name (e.g. validate.example.com)."
            ));
        }

        let timeout = wh.timeout_seconds.trim();
        if !timeout.is_empty()
            && !timeout
                .parse::<u32>()
                .is_ok_and(|secs| (1..=30).contains(&secs))
        {
            return Some(format!(
                "Webhook #{num}: timeoutSeconds '{timeout}' must be an integer between 1 and 30."
            ));
        }

        match wh.client_mode {
            WebhookClientConfigMode::Service => {
                if wh.service_namespace.trim().is_empty() {
                    return Some(format!(
                        "Webhook #{num}: service namespace is required in Service mode."
                    ));
                }
                if wh.service_name.trim().is_empty() {
                    return Some(format!(
                        "Webhook #{num}: service name is required in Service mode."
                    ));
                }
                let path = wh.service_path.trim();
                if !path.is_empty() && !path.starts_with('/') {
                    return Some(format!(
                        "Webhook #{num}: service path '{path}' must start with '/'."
                    ));
                }
                let port = wh.service_port.trim();
                if !port.is_empty() && !is_valid_port(port) {
                    return Some(format!(
                        "Webhook #{num}: service port '{port}' must be an integer between 1 and 65535."
                    ));
                }
            }
            WebhookClientConfigMode::Url => {
                let url = wh.url.trim();
                let valid_scheme = url
                    .strip_prefix("https://")
                    .or_else(|| url.strip_prefix("http://"))
                    .is_some_and(|rest| !rest.is_empty());
                if !valid_scheme {
                    return Some(format!(
                        "Webhook #{num}: URL '{url}' must start with https:// or http://."
                    ));
                }
            }
        }
    }
    None
}

#[cfg(test)]
#[path = "../../tests/edit_forms_admission_webhook.rs"]
mod tests;
