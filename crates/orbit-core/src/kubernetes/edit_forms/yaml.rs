use serde_json::Value;

use super::*;

pub fn strip_generated_resource_fields(raw_data: &Value) -> Value {
    let Some(map) = raw_data.as_object() else {
        return raw_data.clone();
    };
    let mut cleaned = map.clone();
    cleaned.remove("status");

    if let Some(Value::Object(meta)) = cleaned.get_mut("metadata") {
        for field in GENERATED_METADATA_FIELDS {
            meta.remove(*field);
        }
    }

    Value::Object(cleaned)
}

pub fn merge_preserved_server_fields(edited: &Value, server_snapshot: &Value) -> Value {
    let Some(edited_map) = edited.as_object() else {
        return edited.clone();
    };
    let Some(server_map) = server_snapshot.as_object() else {
        return edited.clone();
    };

    let mut merged = edited_map.clone();
    if !merged.contains_key("status")
        && let Some(status) = server_map.get("status")
    {
        merged.insert("status".to_string(), status.clone());
    }

    if let Some(server_meta) = server_map.get("metadata").and_then(Value::as_object) {
        let target_meta = ensure_object_mut(&mut merged, "metadata");
        for field in PRESERVED_SERVER_METADATA_FIELDS {
            if !target_meta.contains_key(*field)
                && let Some(val) = server_meta.get(*field)
            {
                target_meta.insert((*field).to_string(), val.clone());
            }
        }
    }

    Value::Object(merged)
}

pub fn format_editable_resource_yaml(raw_data: &Value) -> Result<String, String> {
    format_raw_resource_yaml(&strip_generated_resource_fields(raw_data))
}

pub fn transition_edit_mode(
    target_mode: EditMode,
    kind: &str,
    raw_data: &Value,
    yaml_content: &str,
) -> Result<EditModeTransition, String> {
    match target_mode {
        EditMode::Yaml => {
            let next_yaml = format_editable_resource_yaml(raw_data)?;
            Ok(EditModeTransition {
                mode: EditMode::Yaml,
                raw_data: raw_data.clone(),
                yaml_content: next_yaml,
                form_model: None,
            })
        }
        EditMode::Form => {
            let parsed = parse_resource_yaml(yaml_content)?;
            let merged = merge_preserved_server_fields(&parsed, raw_data);
            let form_model = extract_edit_form(kind, &merged);
            Ok(EditModeTransition {
                mode: EditMode::Form,
                raw_data: merged,
                yaml_content: yaml_content.to_string(),
                form_model: Some(form_model),
            })
        }
    }
}
