use serde_json::{Map, Value};

/// Merges `user_overrides` onto `chart_defaults` following Helm v3 `CoalesceTables` semantics:
/// - Objects are merged recursively.
/// - Explicit `Value::Null` in `user_overrides` removes the key from the resulting object.
/// - Scalars and arrays in `user_overrides` replace the default value wholesale.
pub fn coalesce_values(chart_defaults: &Value, user_overrides: &Value) -> Value {
    match (chart_defaults, user_overrides) {
        (_, Value::Null) => chart_defaults.clone(),
        (Value::Object(defaults_map), Value::Object(overrides_map)) => {
            let mut merged: Map<String, Value> = defaults_map.clone();
            for (key, override_val) in overrides_map {
                if override_val.is_null() {
                    merged.remove(key);
                    continue;
                }
                match merged.get(key) {
                    Some(default_val @ Value::Object(_)) if override_val.is_object() => {
                        merged.insert(key.clone(), coalesce_values(default_val, override_val));
                    }
                    _ => {
                        merged.insert(key.clone(), strip_null_keys(override_val));
                    }
                }
            }
            Value::Object(merged)
        }
        (_, other) => strip_null_keys(other),
    }
}

fn strip_null_keys(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut cleaned = Map::with_capacity(map.len());
            for (k, v) in map {
                if !v.is_null() {
                    cleaned.insert(k.clone(), strip_null_keys(v));
                }
            }
            Value::Object(cleaned)
        }
        other => other.clone(),
    }
}

/// Formats a Helm values JSON tree as YAML.
///
/// Returns an empty string for `Value::Null` or an empty object (`{}`) so UI surfaces
/// can distinguish "no user-supplied overrides" cleanly.
pub fn format_values_yaml(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::Object(map) if map.is_empty() => String::new(),
        _ => serde_yaml_ng::to_string(value).unwrap_or_default(),
    }
}
