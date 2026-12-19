use std::collections::BTreeMap;
use std::time::Duration;

use k8s_openapi::apiextensions_apiserver::pkg::apis::apiextensions::v1::{
    CustomResourceDefinition, CustomResourceDefinitionVersion, JSONSchemaProps,
};
use k8s_openapi::apimachinery::pkg::apis::meta::v1::Time;
use kube::api::{Api, ApiResource, DeleteParams, DynamicObject, ListParams, PostParams};
use kube::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::kubernetes::delete::is_not_found_error;
use crate::kubernetes::namespaces::format_age;
use crate::kubernetes::raw::{compute_resource_dry_run_diff, dry_run_post_params, is_conflict_error};
use crate::kubernetes::yaml_diff::YamlDiff;

pub const CRD_FETCH_TIMEOUT: Duration = Duration::from_secs(10);
pub const DYNAMIC_RESOURCE_APPLY_TIMEOUT: Duration = Duration::from_secs(30);
pub const DYNAMIC_RESOURCE_DELETE_TIMEOUT: Duration = Duration::from_secs(15);
const CONFLICT_RETRY_MAX_ATTEMPTS: usize = 3;
const CONFLICT_RETRY_BACKOFF: Duration = Duration::from_millis(50);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CrdScope {
    Namespaced,
    Cluster,
}

impl CrdScope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Namespaced => "Namespaced",
            Self::Cluster => "Cluster",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrdPrinterColumn {
    pub name: String,
    pub column_type: String,
    pub json_path: String,
    pub description: Option<String>,
    pub priority: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrdSchemaProperty {
    pub name: String,
    pub property_type: String,
    pub required: bool,
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrdVersionInfo {
    pub name: String,
    pub served: bool,
    pub storage: bool,
    pub deprecated: bool,
    pub deprecation_warning: Option<String>,
    pub printer_columns: Vec<CrdPrinterColumn>,
    pub schema_properties: Vec<CrdSchemaProperty>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrdInfo {
    pub name: String,
    pub group: String,
    pub kind: String,
    pub plural: String,
    pub singular: String,
    pub short_names: Vec<String>,
    pub scope: CrdScope,
    pub preferred_version: String,
    pub versions: Vec<CrdVersionInfo>,
    pub age: String,
    pub created_at: Option<String>,
    pub labels: BTreeMap<String, String>,
    pub annotations: BTreeMap<String, String>,
}

impl CrdInfo {
    pub fn preferred_version_info(&self) -> Option<&CrdVersionInfo> {
        self.versions
            .iter()
            .find(|v| v.name == self.preferred_version)
            .or_else(|| self.versions.first())
    }

    pub fn to_dynamic_spec(&self) -> DynamicResourceSpec {
        DynamicResourceSpec {
            crd_name: self.name.clone(),
            group: self.group.clone(),
            version: self.preferred_version.clone(),
            kind: self.kind.clone(),
            plural: self.plural.clone(),
            scope: self.scope,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicResourceSpec {
    pub crd_name: String,
    pub group: String,
    pub version: String,
    pub kind: String,
    pub plural: String,
    pub scope: CrdScope,
}

impl DynamicResourceSpec {
    pub fn api_version(&self) -> String {
        if self.group.is_empty() {
            self.version.clone()
        } else {
            format!("{}/{}", self.group, self.version)
        }
    }

    pub fn to_api_resource(&self) -> ApiResource {
        ApiResource {
            group: self.group.clone(),
            version: self.version.clone(),
            api_version: self.api_version(),
            kind: self.kind.clone(),
            plural: self.plural.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicResourceItem {
    pub name: String,
    pub namespace: Option<String>,
    pub uid: String,
    pub age: String,
    pub created_at: Option<String>,
    pub labels: BTreeMap<String, String>,
    pub annotations: BTreeMap<String, String>,
    pub column_values: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CrdDiscoveryError {
    Forbidden(String),
    Timeout(String),
    Api(String),
}

impl CrdDiscoveryError {
    pub fn is_forbidden(&self) -> bool {
        matches!(self, Self::Forbidden(_))
    }

    pub fn message(&self) -> &str {
        match self {
            Self::Forbidden(msg) | Self::Timeout(msg) | Self::Api(msg) => msg,
        }
    }
}

impl std::fmt::Display for CrdDiscoveryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

pub fn classify_crd_error(err: kube::Error) -> CrdDiscoveryError {
    match err {
        kube::Error::Api(api_err) if api_err.code == 403 || api_err.reason == "Forbidden" => {
            CrdDiscoveryError::Forbidden(api_err.message)
        }
        kube::Error::Api(api_err) => CrdDiscoveryError::Api(api_err.message),
        other => CrdDiscoveryError::Api(other.to_string()),
    }
}

fn extract_schema_properties(schema: &JSONSchemaProps) -> Vec<CrdSchemaProperty> {
    let Some(root_props) = schema.properties.as_ref() else {
        return Vec::new();
    };

    // Prefer top-level `spec` properties when present, falling back to root properties.
    let (target_props, required_list) = if let Some(spec_schema) = root_props.get("spec") {
        if let Some(spec_props) = spec_schema.properties.as_ref() {
            (spec_props, spec_schema.required.as_deref().unwrap_or(&[]))
        } else {
            (root_props, schema.required.as_deref().unwrap_or(&[]))
        }
    } else {
        (root_props, schema.required.as_deref().unwrap_or(&[]))
    };

    target_props
        .iter()
        .map(|(name, prop)| CrdSchemaProperty {
            name: name.clone(),
            property_type: prop
                .type_
                .clone()
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| "object".to_string()),
            required: required_list.iter().any(|req| req == name),
            description: prop
                .description
                .as_deref()
                .map(str::trim)
                .filter(|d| !d.is_empty())
                .map(str::to_string),
        })
        .collect()
}

fn version_to_info(version: &CustomResourceDefinitionVersion) -> CrdVersionInfo {
    let printer_columns = version
        .additional_printer_columns
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .map(|col| CrdPrinterColumn {
            name: col.name.clone(),
            column_type: col.type_.clone(),
            json_path: col.json_path.clone(),
            description: col
                .description
                .as_deref()
                .map(str::trim)
                .filter(|d| !d.is_empty())
                .map(str::to_string),
            priority: col.priority.unwrap_or(0),
        })
        .collect();

    let schema_properties = version
        .schema
        .as_ref()
        .and_then(|s| s.open_api_v3_schema.as_ref())
        .map(extract_schema_properties)
        .unwrap_or_default();

    CrdVersionInfo {
        name: version.name.clone(),
        served: version.served,
        storage: version.storage,
        deprecated: version.deprecated.unwrap_or(false),
        deprecation_warning: version
            .deprecation_warning
            .as_deref()
            .map(str::trim)
            .filter(|w| !w.is_empty())
            .map(str::to_string),
        printer_columns,
        schema_properties,
    }
}

pub fn crd_to_info(crd: &CustomResourceDefinition) -> CrdInfo {
    let name = crd.metadata.name.clone().unwrap_or_default();
    let age = format_age(&crd.metadata.creation_timestamp);
    let created_at = crd
        .metadata
        .creation_timestamp
        .as_ref()
        .map(|ts| ts.0.to_rfc3339());
    let labels = crd.metadata.labels.clone().unwrap_or_default();
    let annotations = crd.metadata.annotations.clone().unwrap_or_default();

    let scope = if crd.spec.scope.eq_ignore_ascii_case("Cluster") {
        CrdScope::Cluster
    } else {
        CrdScope::Namespaced
    };

    let versions: Vec<CrdVersionInfo> = crd.spec.versions.iter().map(version_to_info).collect();

    let preferred_version = versions
        .iter()
        .find(|v| v.storage && v.served)
        .or_else(|| versions.iter().find(|v| v.served))
        .or_else(|| versions.first())
        .map(|v| v.name.clone())
        .unwrap_or_default();

    let singular = crd
        .spec
        .names
        .singular
        .clone()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| crd.spec.names.kind.to_ascii_lowercase());

    CrdInfo {
        name,
        group: crd.spec.group.clone(),
        kind: crd.spec.names.kind.clone(),
        plural: crd.spec.names.plural.clone(),
        singular,
        short_names: crd.spec.names.short_names.clone().unwrap_or_default(),
        scope,
        preferred_version,
        versions,
        age,
        created_at,
        labels,
        annotations,
    }
}

#[derive(Debug, PartialEq, Eq)]
enum PathSegment {
    Field(String),
    Index(usize),
    Filter { field: String, value: String },
}

fn parse_json_path(path: &str) -> Vec<PathSegment> {
    let trimmed = path.trim();
    let s = trimmed.strip_prefix('$').unwrap_or(trimmed);
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    let mut segments = Vec::new();

    while i < chars.len() {
        if chars[i] == '.' {
            i += 1;
            continue;
        }
        if chars[i] == '[' {
            i += 1;
            let start = i;
            let mut depth = 1usize;
            while i < chars.len() && depth > 0 {
                if chars[i] == '[' {
                    depth += 1;
                } else if chars[i] == ']' {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                i += 1;
            }
            let inner: String = chars[start..i].iter().collect();
            if i < chars.len() && chars[i] == ']' {
                i += 1;
            }
            let inner = inner.trim();
            if let Some(filter_seg) = parse_filter_predicate(inner) {
                segments.push(filter_seg);
            } else if let Ok(idx) = inner.parse::<usize>() {
                segments.push(PathSegment::Index(idx));
            } else {
                let unquoted = inner
                    .strip_prefix('\'')
                    .and_then(|v| v.strip_suffix('\''))
                    .or_else(|| inner.strip_prefix('"').and_then(|v| v.strip_suffix('"')))
                    .unwrap_or(inner);
                if !unquoted.is_empty() {
                    segments.push(PathSegment::Field(unquoted.to_string()));
                }
            }
            continue;
        }

        let mut field = String::new();
        while i < chars.len() && chars[i] != '.' && chars[i] != '[' {
            if chars[i] == '\\' && i + 1 < chars.len() {
                i += 1;
                field.push(chars[i]);
            } else {
                field.push(chars[i]);
            }
            i += 1;
        }
        if !field.is_empty() {
            segments.push(PathSegment::Field(field));
        }
    }

    segments
}

fn parse_filter_predicate(inner: &str) -> Option<PathSegment> {
    let body = inner.strip_prefix("?(")?.strip_suffix(')')?.trim();
    let (lhs, rhs) = body.split_once("==")?;
    let field = lhs.trim().strip_prefix("@.")?.trim();
    let rhs = rhs.trim();
    let value = rhs
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .or_else(|| rhs.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
        .unwrap_or(rhs);
    if field.is_empty() {
        return None;
    }
    Some(PathSegment::Filter {
        field: field.to_string(),
        value: value.to_string(),
    })
}

fn format_json_value(val: &Value, col_type: &str) -> String {
    match val {
        Value::Null => "-".to_string(),
        Value::String(s) => {
            if s.is_empty() {
                return "-".to_string();
            }
            if col_type.eq_ignore_ascii_case("date") {
                if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(s) {
                    return format_age(&Some(Time(dt.with_timezone(&chrono::Utc))));
                }
            }
            s.clone()
        }
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::Array(items) => {
            if items.is_empty() {
                return "-".to_string();
            }
            let all_scalar = items
                .iter()
                .all(|item| matches!(item, Value::String(_) | Value::Number(_) | Value::Bool(_)));
            if all_scalar {
                items
                    .iter()
                    .map(|item| format_json_value(item, "string"))
                    .collect::<Vec<_>>()
                    .join(", ")
            } else {
                serde_json::to_string(val).unwrap_or_else(|_| "-".to_string())
            }
        }
        Value::Object(_) => serde_json::to_string(val).unwrap_or_else(|_| "-".to_string()),
    }
}

pub fn evaluate_json_path(root: &Value, path: &str, col_type: &str) -> String {
    let segments = parse_json_path(path);
    if segments.is_empty() {
        return "-".to_string();
    }

    let mut current = root;
    for segment in segments {
        match segment {
            PathSegment::Field(key) => {
                let Some(next) = current.get(&key) else {
                    return "-".to_string();
                };
                current = next;
            }
            PathSegment::Index(idx) => {
                let Some(next) = current.as_array().and_then(|arr| arr.get(idx)) else {
                    return "-".to_string();
                };
                current = next;
            }
            PathSegment::Filter { field, value } => {
                let Some(arr) = current.as_array() else {
                    return "-".to_string();
                };
                let matched = arr.iter().find(|item| {
                    item.get(&field)
                        .map(|v| match v {
                            Value::String(s) => s == &value,
                            Value::Bool(b) => b.to_string() == value,
                            Value::Number(n) => n.to_string() == value,
                            _ => false,
                        })
                        .unwrap_or(false)
                });
                let Some(next) = matched else {
                    return "-".to_string();
                };
                current = next;
            }
        }
    }

    format_json_value(current, col_type)
}

pub fn dynamic_object_to_item(
    obj: &DynamicObject,
    columns: &[CrdPrinterColumn],
) -> DynamicResourceItem {
    let name = obj.metadata.name.clone().unwrap_or_default();
    let namespace = obj.metadata.namespace.clone().filter(|ns| !ns.is_empty());
    let uid = obj.metadata.uid.clone().unwrap_or_default();
    let age = format_age(&obj.metadata.creation_timestamp);
    let created_at = obj
        .metadata
        .creation_timestamp
        .as_ref()
        .map(|ts| ts.0.to_rfc3339());
    let labels = obj.metadata.labels.clone().unwrap_or_default();
    let annotations = obj.metadata.annotations.clone().unwrap_or_default();

    let raw_value = serde_json::to_value(obj).unwrap_or(Value::Null);
    let column_values = columns
        .iter()
        .map(|col| evaluate_json_path(&raw_value, &col.json_path, &col.column_type))
        .collect();

    DynamicResourceItem {
        name,
        namespace,
        uid,
        age,
        created_at,
        labels,
        annotations,
        column_values,
    }
}

pub async fn discover_crds(client: &Client) -> Result<Vec<CrdInfo>, CrdDiscoveryError> {
    let api: Api<CustomResourceDefinition> = Api::all(client.clone());
    match tokio::time::timeout(CRD_FETCH_TIMEOUT, api.list(&ListParams::default())).await {
        Ok(Ok(list)) => {
            let mut crds: Vec<CrdInfo> = list.items.iter().map(crd_to_info).collect();
            crds.sort_by(|a, b| a.group.cmp(&b.group).then_with(|| a.kind.cmp(&b.kind)));
            Ok(crds)
        }
        Ok(Err(err)) => Err(classify_crd_error(err)),
        Err(_) => Err(CrdDiscoveryError::Timeout(
            "Timed out discovering CustomResourceDefinitions after 10s".to_string(),
        )),
    }
}

fn dynamic_api_for_spec(
    client: &Client,
    spec: &DynamicResourceSpec,
    namespace: Option<&str>,
) -> Result<Api<DynamicObject>, CrdDiscoveryError> {
    let ar = spec.to_api_resource();
    match spec.scope {
        CrdScope::Cluster => Ok(Api::all_with(client.clone(), &ar)),
        CrdScope::Namespaced => match namespace.map(str::trim).filter(|ns| !ns.is_empty()) {
            Some(ns) => Ok(Api::namespaced_with(client.clone(), ns, &ar)),
            None => Err(CrdDiscoveryError::Api(format!(
                "Namespace is required for namespaced resource {}",
                spec.kind
            ))),
        },
    }
}

pub async fn list_dynamic_resources(
    client: &Client,
    spec: &DynamicResourceSpec,
    columns: &[CrdPrinterColumn],
) -> Result<Vec<DynamicResourceItem>, CrdDiscoveryError> {
    let ar = spec.to_api_resource();
    let api: Api<DynamicObject> = Api::all_with(client.clone(), &ar);
    match tokio::time::timeout(CRD_FETCH_TIMEOUT, api.list(&ListParams::default())).await {
        Ok(Ok(list)) => Ok(list
            .items
            .iter()
            .map(|obj| dynamic_object_to_item(obj, columns))
            .collect()),
        Ok(Err(err)) => Err(classify_crd_error(err)),
        Err(_) => Err(CrdDiscoveryError::Timeout(format!(
            "Timed out listing {} resources after 10s",
            spec.kind
        ))),
    }
}

pub async fn get_dynamic_resource_raw(
    client: &Client,
    spec: &DynamicResourceSpec,
    namespace: Option<&str>,
    name: &str,
) -> Result<Value, CrdDiscoveryError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(CrdDiscoveryError::Api(format!(
            "Resource name is required for {}",
            spec.kind
        )));
    }

    let api = dynamic_api_for_spec(client, spec, namespace)?;
    match tokio::time::timeout(CRD_FETCH_TIMEOUT, api.get(name)).await {
        Ok(Ok(obj)) => {
            let mut val = serde_json::to_value(&obj)
                .map_err(|e| CrdDiscoveryError::Api(format!("Failed to serialize {}: {e}", spec.kind)))?;
            if let Value::Object(ref mut map) = val {
                map.entry("apiVersion".to_string())
                    .or_insert_with(|| Value::String(spec.api_version()));
                map.entry("kind".to_string())
                    .or_insert_with(|| Value::String(spec.kind.clone()));
            }
            Ok(val)
        }
        Ok(Err(err)) => Err(classify_crd_error(err)),
        Err(_) => Err(CrdDiscoveryError::Timeout(format!(
            "Timed out fetching {} '{name}' after 10s",
            spec.kind
        ))),
    }
}

pub fn format_dynamic_yaml(raw: &Value) -> Result<String, String> {
    serde_yaml_ng::to_string(raw).map_err(|e| format!("Failed to format YAML: {e}"))
}

pub async fn fetch_dynamic_resource_yaml(
    client: &Client,
    spec: &DynamicResourceSpec,
    namespace: Option<&str>,
    name: &str,
) -> Result<String, String> {
    let raw = get_dynamic_resource_raw(client, spec, namespace, name)
        .await
        .map_err(|e| e.message().to_string())?;
    format_dynamic_yaml(&raw)
}

pub async fn apply_dynamic_resource(
    client: &Client,
    spec: &DynamicResourceSpec,
    namespace: Option<&str>,
    name: &str,
    mut raw_json: Value,
) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(format!("Resource name is required for {}", spec.kind));
    }
    let api = dynamic_api_for_spec(client, spec, namespace).map_err(|e| e.message().to_string())?;

    if let Value::Object(ref mut map) = raw_json {
        map.entry("apiVersion".to_string())
            .or_insert_with(|| Value::String(spec.api_version()));
        map.entry("kind".to_string())
            .or_insert_with(|| Value::String(spec.kind.clone()));
    }

    let apply_future = async {
        for attempt in 0..CONFLICT_RETRY_MAX_ATTEMPTS {
            let obj: DynamicObject = serde_json::from_value(raw_json.clone())
                .map_err(|e| format!("Invalid {} payload: {e}", spec.kind))?;
            match api.replace(name, &PostParams::default(), &obj).await {
                Ok(_) => return Ok(format!("Updated {} '{name}'", spec.kind)),
                Err(kube::Error::Api(api_err))
                    if api_err.code == 409 && attempt + 1 < CONFLICT_RETRY_MAX_ATTEMPTS =>
                {
                    tokio::time::sleep(CONFLICT_RETRY_BACKOFF).await;
                    if let Ok(latest) = api.get(name).await {
                        if let (Some(rv), Some(meta)) = (
                            latest.metadata.resource_version,
                            raw_json.get_mut("metadata").and_then(Value::as_object_mut),
                        ) {
                            meta.insert("resourceVersion".to_string(), Value::String(rv));
                        }
                    }
                }
                Err(kube::Error::Api(api_err)) => return Err(api_err.message),
                Err(err) => return Err(err.to_string()),
            }
        }
        Err(format!(
            "Conflict updating {} '{name}' after {CONFLICT_RETRY_MAX_ATTEMPTS} attempts",
            spec.kind
        ))
    };

    match tokio::time::timeout(DYNAMIC_RESOURCE_APPLY_TIMEOUT, apply_future).await {
        Ok(res) => res,
        Err(_) => Err(format!(
            "Timed out updating {} '{name}' after {}s",
            spec.kind,
            DYNAMIC_RESOURCE_APPLY_TIMEOUT.as_secs()
        )),
    }
}

pub async fn dry_run_apply_dynamic_resource(
    client: &Client,
    spec: &DynamicResourceSpec,
    namespace: Option<&str>,
    name: &str,
    mut raw_json: Value,
) -> Result<YamlDiff, (String, bool)> {
    let name = name.trim();
    if name.is_empty() {
        return Err((format!("Resource name is required for {}", spec.kind), false));
    }
    let api = dynamic_api_for_spec(client, spec, namespace)
        .map_err(|e| (e.message().to_string(), false))?;

    if let Value::Object(ref mut map) = raw_json {
        map.entry("apiVersion".to_string())
            .or_insert_with(|| Value::String(spec.api_version()));
        map.entry("kind".to_string())
            .or_insert_with(|| Value::String(spec.kind.clone()));
    }

    let obj: DynamicObject = serde_json::from_value(raw_json)
        .map_err(|e| (format!("Invalid {} payload: {e}", spec.kind), false))?;

    let dry_run_params = dry_run_post_params();
    let dry_run_obj = tokio::time::timeout(
        DYNAMIC_RESOURCE_APPLY_TIMEOUT,
        api.replace(name, &dry_run_params, &obj),
    )
    .await
    .map_err(|_| {
        (
            format!(
                "Timed out running dry-run for {} '{name}' after {}s",
                spec.kind,
                DYNAMIC_RESOURCE_APPLY_TIMEOUT.as_secs()
            ),
            false,
        )
    })?
    .map_err(|err| {
        let is_conflict = is_conflict_error(&err);
        let message = match err {
            kube::Error::Api(api_err) => api_err.message,
            other => other.to_string(),
        };
        (message, is_conflict)
    })?;

    let mut dry_run_val = serde_json::to_value(&dry_run_obj)
        .map_err(|e| (format!("Failed to serialize dry-run {}: {e}", spec.kind), false))?;
    if let Value::Object(ref mut map) = dry_run_val {
        map.entry("apiVersion".to_string())
            .or_insert_with(|| Value::String(spec.api_version()));
        map.entry("kind".to_string())
            .or_insert_with(|| Value::String(spec.kind.clone()));
    }

    let live = get_dynamic_resource_raw(client, spec, namespace, name)
        .await
        .map_err(|e| (e.message().to_string(), false))?;

    compute_resource_dry_run_diff(&live, &dry_run_val, false).map_err(|e| (e, false))
}

pub async fn delete_dynamic_resource(
    client: &Client,
    spec: &DynamicResourceSpec,
    namespace: Option<&str>,
    name: &str,
) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(format!("Resource name is required for {}", spec.kind));
    }
    let api = dynamic_api_for_spec(client, spec, namespace).map_err(|e| e.message().to_string())?;

    match tokio::time::timeout(
        DYNAMIC_RESOURCE_DELETE_TIMEOUT,
        api.delete(name, &DeleteParams::default()),
    )
    .await
    {
        Ok(Ok(_)) => Ok(format!("Deleted {} '{name}'", spec.kind)),
        Ok(Err(err)) if is_not_found_error(&err) => {
            Ok(format!("{} '{name}' was already deleted", spec.kind))
        }
        Ok(Err(kube::Error::Api(api_err))) => Err(api_err.message),
        Ok(Err(err)) => Err(err.to_string()),
        Err(_) => Err(format!(
            "Timed out deleting {} '{name}' after {}s",
            spec.kind,
            DYNAMIC_RESOURCE_DELETE_TIMEOUT.as_secs()
        )),
    }
}

#[cfg(test)]
#[path = "tests/crds.rs"]
mod tests;
