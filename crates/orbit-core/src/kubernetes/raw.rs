use std::time::Duration;

use k8s_openapi::api::admissionregistration::v1::{
    MutatingWebhookConfiguration, ValidatingWebhookConfiguration,
};
use k8s_openapi::api::apps::v1::{DaemonSet, Deployment, ReplicaSet, StatefulSet};
use k8s_openapi::api::autoscaling::v2::HorizontalPodAutoscaler;
use k8s_openapi::api::batch::v1::{CronJob, Job};
use k8s_openapi::api::core::v1::{
    ConfigMap, LimitRange, Namespace, Node, PersistentVolume, PersistentVolumeClaim, Pod,
    ResourceQuota, Secret, Service, ServiceAccount,
};
use k8s_openapi::api::networking::v1::{Ingress, NetworkPolicy};
use k8s_openapi::api::rbac::v1::{ClusterRole, ClusterRoleBinding, Role, RoleBinding};
use k8s_openapi::api::storage::v1::StorageClass;
use k8s_openapi::apiextensions_apiserver::pkg::apis::apiextensions::v1::CustomResourceDefinition;
use k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta;
use k8s_openapi::Metadata;
use kube::{
    api::{Api, PostParams},
    Client,
};
use serde_json::{json, Value};

use crate::kubernetes::edit_forms::format_editable_resource_yaml;
use crate::kubernetes::models::{EventInfo, ResourceApiScope};
use crate::kubernetes::yaml_diff::{compute_yaml_diff, YamlDiff};

pub const RESOURCE_YAML_FETCH_TIMEOUT: Duration = Duration::from_secs(10);
pub const RESOURCE_APPLY_TIMEOUT: Duration = Duration::from_secs(30);
const CONFLICT_RETRY_MAX_ATTEMPTS: usize = 3;
const CONFLICT_RETRY_BACKOFF: Duration = Duration::from_millis(50);

pub fn resolve_resource_scope(kind: &str) -> Option<ResourceApiScope> {
    match kind {
        "Pod"
        | "Deployment"
        | "StatefulSet"
        | "DaemonSet"
        | "ReplicaSet"
        | "Job"
        | "CronJob"
        | "Service"
        | "ConfigMap"
        | "Secret"
        | "PersistentVolumeClaim"
        | "NetworkPolicy"
        | "Ingress"
        | "HorizontalPodAutoscaler"
        | "ResourceQuota"
        | "LimitRange"
        | "ServiceAccount"
        | "Role"
        | "RoleBinding" => Some(ResourceApiScope::Namespaced),
        "Node"
        | "Namespace"
        | "PersistentVolume"
        | "StorageClass"
        | "CustomResourceDefinition"
        | "ValidatingWebhookConfiguration"
        | "MutatingWebhookConfiguration"
        | "ClusterRole"
        | "ClusterRoleBinding" => Some(ResourceApiScope::ClusterScoped),
        _ => None,
    }
}

fn api_error(status: &str, message: String, reason: &str, code: u16) -> kube::Error {
    kube::Error::Api(kube::error::ErrorResponse {
        status: status.to_string(),
        message,
        reason: reason.to_string(),
        code,
    })
}

fn default_api_version(kind: &str) -> &'static str {
    match kind {
        "Pod"
        | "Service"
        | "ConfigMap"
        | "Secret"
        | "PersistentVolume"
        | "PersistentVolumeClaim"
        | "Namespace"
        | "Node"
        | "ResourceQuota"
        | "LimitRange"
        | "ServiceAccount" => "v1",
        "Role" | "RoleBinding" | "ClusterRole" | "ClusterRoleBinding" => {
            "rbac.authorization.k8s.io/v1"
        }
        "Deployment" | "StatefulSet" | "DaemonSet" | "ReplicaSet" => "apps/v1",
        "Job" | "CronJob" => "batch/v1",
        "HorizontalPodAutoscaler" => "autoscaling/v2",
        "NetworkPolicy" | "Ingress" => "networking.k8s.io/v1",
        "ValidatingWebhookConfiguration" | "MutatingWebhookConfiguration" => {
            "admissionregistration.k8s.io/v1"
        }
        "StorageClass" => "storage.k8s.io/v1",
        "CustomResourceDefinition" => "apiextensions.k8s.io/v1",
        _ => "",
    }
}

fn to_json_val<T: serde::Serialize>(val: &T, kind: &str) -> Result<Value, kube::Error> {
    let mut json = serde_json::to_value(val).map_err(|e| {
        api_error(
            "Failure",
            format!("Failed to serialize {kind}: {e}"),
            "InternalError",
            500,
        )
    })?;

    if let Value::Object(ref mut map) = json {
        if !map.contains_key("kind") || map.get("kind").map(|v| v.is_null()).unwrap_or(false) {
            map.insert("kind".to_string(), Value::String(kind.to_string()));
        }
        if !map.contains_key("apiVersion")
            || map
                .get("apiVersion")
                .map(|v| v.is_null())
                .unwrap_or(false)
        {
            let api_version = default_api_version(kind);
            if !api_version.is_empty() {
                map.insert(
                    "apiVersion".to_string(),
                    Value::String(api_version.to_string()),
                );
            }
        }
    }

    Ok(json)
}

async fn get_namespaced_raw<K>(
    client: &Client,
    namespace: &str,
    kind: &str,
    name: &str,
) -> Result<Value, kube::Error>
where
    K: kube::Resource<Scope = k8s_openapi::NamespaceResourceScope>
        + serde::Serialize
        + serde::de::DeserializeOwned
        + Clone
        + std::fmt::Debug,
    <K as kube::Resource>::DynamicType: Default,
{
    let api: Api<K> = Api::namespaced(client.clone(), namespace);
    let resource = api.get(name).await?;
    to_json_val(&resource, kind)
}

async fn get_cluster_raw<K>(client: &Client, kind: &str, name: &str) -> Result<Value, kube::Error>
where
    K: kube::Resource<Scope = k8s_openapi::ClusterResourceScope>
        + serde::Serialize
        + serde::de::DeserializeOwned
        + Clone
        + std::fmt::Debug,
    <K as kube::Resource>::DynamicType: Default,
{
    let api: Api<K> = Api::all(client.clone());
    let resource = api.get(name).await?;
    to_json_val(&resource, kind)
}

pub async fn get_resource_raw(
    client: &Client,
    namespace: Option<&str>,
    kind: &str,
    name: &str,
) -> Result<Value, kube::Error> {
    let name = name.trim();
    if name.is_empty() {
        return Err(api_error(
            "Failure",
            format!("Resource name is required for {kind}"),
            "BadRequest",
            400,
        ));
    }

    let scope = resolve_resource_scope(kind);
    if kind != "Policy" && scope.is_none() {
        return Err(api_error(
            "Failure",
            format!("Unsupported get resource kind: {kind}"),
            "BadRequest",
            400,
        ));
    }

    let require_namespace = || -> Result<&str, kube::Error> {
        namespace
            .map(str::trim)
            .filter(|ns| !ns.is_empty())
            .ok_or_else(|| {
                api_error(
                    "Failure",
                    format!("Namespace is required for {kind}"),
                    "BadRequest",
                    400,
                )
            })
    };

    match kind {
        "Pod" => get_namespaced_raw::<Pod>(client, require_namespace()?, kind, name).await,
        "Deployment" => {
            get_namespaced_raw::<Deployment>(client, require_namespace()?, kind, name).await
        }
        "StatefulSet" => {
            get_namespaced_raw::<StatefulSet>(client, require_namespace()?, kind, name).await
        }
        "DaemonSet" => {
            get_namespaced_raw::<DaemonSet>(client, require_namespace()?, kind, name).await
        }
        "ReplicaSet" => {
            get_namespaced_raw::<ReplicaSet>(client, require_namespace()?, kind, name).await
        }
        "Job" => get_namespaced_raw::<Job>(client, require_namespace()?, kind, name).await,
        "CronJob" => get_namespaced_raw::<CronJob>(client, require_namespace()?, kind, name).await,
        "Service" => get_namespaced_raw::<Service>(client, require_namespace()?, kind, name).await,
        "ConfigMap" => {
            get_namespaced_raw::<ConfigMap>(client, require_namespace()?, kind, name).await
        }
        "Secret" => get_namespaced_raw::<Secret>(client, require_namespace()?, kind, name).await,
        "PersistentVolumeClaim" => {
            get_namespaced_raw::<PersistentVolumeClaim>(client, require_namespace()?, kind, name)
                .await
        }
        "NetworkPolicy" => {
            get_namespaced_raw::<NetworkPolicy>(client, require_namespace()?, kind, name).await
        }
        "Ingress" => get_namespaced_raw::<Ingress>(client, require_namespace()?, kind, name).await,
        "HorizontalPodAutoscaler" => {
            get_namespaced_raw::<HorizontalPodAutoscaler>(client, require_namespace()?, kind, name)
                .await
        }
        "ResourceQuota" => {
            get_namespaced_raw::<ResourceQuota>(client, require_namespace()?, kind, name).await
        }
        "LimitRange" => {
            get_namespaced_raw::<LimitRange>(client, require_namespace()?, kind, name).await
        }
        "ServiceAccount" => {
            get_namespaced_raw::<ServiceAccount>(client, require_namespace()?, kind, name).await
        }
        "Role" => get_namespaced_raw::<Role>(client, require_namespace()?, kind, name).await,
        "RoleBinding" => {
            get_namespaced_raw::<RoleBinding>(client, require_namespace()?, kind, name).await
        }
        "ClusterRole" => get_cluster_raw::<ClusterRole>(client, kind, name).await,
        "ClusterRoleBinding" => get_cluster_raw::<ClusterRoleBinding>(client, kind, name).await,
        "Node" => get_cluster_raw::<Node>(client, kind, name).await,
        "Namespace" => get_cluster_raw::<Namespace>(client, kind, name).await,
        "PersistentVolume" => get_cluster_raw::<PersistentVolume>(client, kind, name).await,
        "StorageClass" => get_cluster_raw::<StorageClass>(client, kind, name).await,
        "CustomResourceDefinition" => {
            get_cluster_raw::<CustomResourceDefinition>(client, kind, name).await
        }
        "ValidatingWebhookConfiguration" => {
            get_cluster_raw::<ValidatingWebhookConfiguration>(client, kind, name).await
        }
        "MutatingWebhookConfiguration" => {
            get_cluster_raw::<MutatingWebhookConfiguration>(client, kind, name).await
        }
        "Policy" => {
            let ns = namespace.map(str::trim).filter(|s| !s.is_empty());
            if let Some(ns) = ns {
                let (np, rq, lr, vwc, mwc) = tokio::join!(
                    get_namespaced_raw::<NetworkPolicy>(client, ns, "NetworkPolicy", name),
                    get_namespaced_raw::<ResourceQuota>(client, ns, "ResourceQuota", name),
                    get_namespaced_raw::<LimitRange>(client, ns, "LimitRange", name),
                    get_cluster_raw::<ValidatingWebhookConfiguration>(
                        client,
                        "ValidatingWebhookConfiguration",
                        name,
                    ),
                    get_cluster_raw::<MutatingWebhookConfiguration>(
                        client,
                        "MutatingWebhookConfiguration",
                        name,
                    ),
                );
                if let Some(res) = [np, rq, lr, vwc, mwc].into_iter().find_map(Result::ok) {
                    return Ok(res);
                }
            } else {
                let (vwc, mwc) = tokio::join!(
                    get_cluster_raw::<ValidatingWebhookConfiguration>(
                        client,
                        "ValidatingWebhookConfiguration",
                        name,
                    ),
                    get_cluster_raw::<MutatingWebhookConfiguration>(
                        client,
                        "MutatingWebhookConfiguration",
                        name,
                    ),
                );
                if let Some(res) = [vwc, mwc].into_iter().find_map(Result::ok) {
                    return Ok(res);
                }
            }
            Err(api_error(
                "Failure",
                format!("Policy resource not found: {name}"),
                "NotFound",
                404,
            ))
        }
        _ => Err(api_error(
            "Failure",
            format!("Unsupported get resource kind: {kind}"),
            "BadRequest",
            400,
        )),
    }
}

pub fn dry_run_post_params() -> PostParams {
    PostParams {
        dry_run: true,
        ..Default::default()
    }
}

pub fn compute_resource_dry_run_diff(
    live: &Value,
    proposed: &Value,
    is_create: bool,
) -> Result<YamlDiff, String> {
    let proposed_yaml = format_editable_resource_yaml(proposed)?;
    let live_yaml = if is_create {
        String::new()
    } else {
        format_editable_resource_yaml(live)?
    };
    Ok(compute_yaml_diff(&live_yaml, &proposed_yaml, is_create))
}

pub fn is_conflict_error(error: &kube::Error) -> bool {
    matches!(error, kube::Error::Api(err) if err.code == 409)
}

pub fn sync_resource_version(target: &mut ObjectMeta, source: &ObjectMeta) {
    if let Some(ref version) = source.resource_version
        && !version.trim().is_empty()
    {
        target.resource_version = Some(version.clone());
    }
}

pub async fn replace_with_conflict_retry<K>(
    api: &Api<K>,
    name: &str,
    post_params: &PostParams,
    parsed: &mut K,
    max_attempts: usize,
) -> Result<K, kube::Error>
where
    K: kube::Resource<DynamicType = ()>
        + Clone
        + serde::de::DeserializeOwned
        + serde::Serialize
        + std::fmt::Debug
        + Metadata<Ty = ObjectMeta>,
{
    if parsed
        .metadata()
        .resource_version
        .as_ref()
        .is_none_or(|v| v.trim().is_empty())
        && let Ok(latest) = api.get(name).await
    {
        sync_resource_version(parsed.metadata_mut(), latest.metadata());
    }

    let max_attempts = max_attempts.max(1);
    let mut attempts = 0;
    loop {
        attempts += 1;
        match api.replace(name, post_params, parsed).await {
            Ok(updated) => return Ok(updated),
            Err(e) if is_conflict_error(&e) && attempts < max_attempts => {
                tracing::warn!(
                    "Resource version conflict (HTTP 409) updating {} '{}', retrying ({}/{})",
                    K::kind(&()),
                    name,
                    attempts,
                    max_attempts
                );
                let latest = api.get(name).await?;
                sync_resource_version(parsed.metadata_mut(), latest.metadata());
                tokio::time::sleep(CONFLICT_RETRY_BACKOFF).await;
            }
            Err(e) => return Err(e),
        }
    }
}

async fn replace_namespaced_raw<K>(
    client: &Client,
    namespace: &str,
    kind: &str,
    name: &str,
    raw_json: Value,
    post_params: &PostParams,
) -> Result<Value, kube::Error>
where
    K: kube::Resource<Scope = k8s_openapi::NamespaceResourceScope, DynamicType = ()>
        + Clone
        + serde::de::DeserializeOwned
        + serde::Serialize
        + std::fmt::Debug
        + Metadata<Ty = ObjectMeta>,
{
    let api: Api<K> = Api::namespaced(client.clone(), namespace);
    let mut parsed: K = serde_json::from_value(raw_json).map_err(|e| {
        api_error(
            "Failure",
            format!("Failed to parse {kind}: {e}"),
            "BadRequest",
            400,
        )
    })?;
    let max_attempts = if post_params.dry_run {
        1
    } else {
        CONFLICT_RETRY_MAX_ATTEMPTS
    };
    let updated = replace_with_conflict_retry(&api, name, post_params, &mut parsed, max_attempts)
        .await?;
    to_json_val(&updated, kind)
}

async fn replace_cluster_raw<K>(
    client: &Client,
    kind: &str,
    name: &str,
    raw_json: Value,
    post_params: &PostParams,
) -> Result<Value, kube::Error>
where
    K: kube::Resource<Scope = k8s_openapi::ClusterResourceScope, DynamicType = ()>
        + Clone
        + serde::de::DeserializeOwned
        + serde::Serialize
        + std::fmt::Debug
        + Metadata<Ty = ObjectMeta>,
{
    let api: Api<K> = Api::all(client.clone());
    let mut parsed: K = serde_json::from_value(raw_json).map_err(|e| {
        api_error(
            "Failure",
            format!("Failed to parse {kind}: {e}"),
            "BadRequest",
            400,
        )
    })?;
    let max_attempts = if post_params.dry_run {
        1
    } else {
        CONFLICT_RETRY_MAX_ATTEMPTS
    };
    let updated = replace_with_conflict_retry(&api, name, post_params, &mut parsed, max_attempts)
        .await?;
    to_json_val(&updated, kind)
}

pub async fn apply_resource(
    client: &Client,
    namespace: Option<&str>,
    kind: &str,
    name: &str,
    raw_json: Value,
) -> Result<Value, kube::Error> {
    apply_resource_with_params(client, namespace, kind, name, raw_json, &PostParams::default())
        .await
}

async fn apply_resource_with_params(
    client: &Client,
    namespace: Option<&str>,
    kind: &str,
    name: &str,
    raw_json: Value,
    post_params: &PostParams,
) -> Result<Value, kube::Error> {
    let name = name.trim();
    if name.is_empty() {
        return Err(api_error(
            "Failure",
            format!("Resource name is required for {kind}"),
            "BadRequest",
            400,
        ));
    }

    let resolved_kind = if kind == "Policy" {
        raw_json
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or(kind)
            .to_string()
    } else {
        kind.to_string()
    };

    if resolve_resource_scope(&resolved_kind).is_none() {
        return Err(api_error(
            "Failure",
            format!("Unsupported apply resource kind: {kind}"),
            "BadRequest",
            400,
        ));
    }

    let require_namespace = || -> Result<&str, kube::Error> {
        namespace
            .map(str::trim)
            .filter(|ns| !ns.is_empty())
            .ok_or_else(|| {
                api_error(
                    "Failure",
                    format!("Namespace is required for {resolved_kind}"),
                    "BadRequest",
                    400,
                )
            })
    };

    match resolved_kind.as_str() {
        "Pod" => {
            replace_namespaced_raw::<Pod>(
                client,
                require_namespace()?,
                &resolved_kind,
                name,
                raw_json,
                post_params,
            )
            .await
        }
        "Deployment" => {
            replace_namespaced_raw::<Deployment>(
                client,
                require_namespace()?,
                &resolved_kind,
                name,
                raw_json,
                post_params,
            )
            .await
        }
        "StatefulSet" => {
            replace_namespaced_raw::<StatefulSet>(
                client,
                require_namespace()?,
                &resolved_kind,
                name,
                raw_json,
                post_params,
            )
            .await
        }
        "DaemonSet" => {
            replace_namespaced_raw::<DaemonSet>(
                client,
                require_namespace()?,
                &resolved_kind,
                name,
                raw_json,
                post_params,
            )
            .await
        }
        "ReplicaSet" => {
            replace_namespaced_raw::<ReplicaSet>(
                client,
                require_namespace()?,
                &resolved_kind,
                name,
                raw_json,
                post_params,
            )
            .await
        }
        "Job" => {
            replace_namespaced_raw::<Job>(
                client,
                require_namespace()?,
                &resolved_kind,
                name,
                raw_json,
                post_params,
            )
            .await
        }
        "CronJob" => {
            replace_namespaced_raw::<CronJob>(
                client,
                require_namespace()?,
                &resolved_kind,
                name,
                raw_json,
                post_params,
            )
            .await
        }
        "Service" => {
            replace_namespaced_raw::<Service>(
                client,
                require_namespace()?,
                &resolved_kind,
                name,
                raw_json,
                post_params,
            )
            .await
        }
        "ConfigMap" => {
            replace_namespaced_raw::<ConfigMap>(
                client,
                require_namespace()?,
                &resolved_kind,
                name,
                raw_json,
                post_params,
            )
            .await
        }
        "Secret" => {
            replace_namespaced_raw::<Secret>(
                client,
                require_namespace()?,
                &resolved_kind,
                name,
                raw_json,
                post_params,
            )
            .await
        }
        "PersistentVolumeClaim" => {
            replace_namespaced_raw::<PersistentVolumeClaim>(
                client,
                require_namespace()?,
                &resolved_kind,
                name,
                raw_json,
                post_params,
            )
            .await
        }
        "NetworkPolicy" => {
            replace_namespaced_raw::<NetworkPolicy>(
                client,
                require_namespace()?,
                &resolved_kind,
                name,
                raw_json,
                post_params,
            )
            .await
        }
        "Ingress" => {
            replace_namespaced_raw::<Ingress>(
                client,
                require_namespace()?,
                &resolved_kind,
                name,
                raw_json,
                post_params,
            )
            .await
        }
        "HorizontalPodAutoscaler" => {
            replace_namespaced_raw::<HorizontalPodAutoscaler>(
                client,
                require_namespace()?,
                &resolved_kind,
                name,
                raw_json,
                post_params,
            )
            .await
        }
        "ResourceQuota" => {
            replace_namespaced_raw::<ResourceQuota>(
                client,
                require_namespace()?,
                &resolved_kind,
                name,
                raw_json,
                post_params,
            )
            .await
        }
        "LimitRange" => {
            replace_namespaced_raw::<LimitRange>(
                client,
                require_namespace()?,
                &resolved_kind,
                name,
                raw_json,
                post_params,
            )
            .await
        }
        "Node" => {
            replace_cluster_raw::<Node>(client, &resolved_kind, name, raw_json, post_params).await
        }
        "Namespace" => {
            replace_cluster_raw::<Namespace>(client, &resolved_kind, name, raw_json, post_params)
                .await
        }
        "PersistentVolume" => {
            replace_cluster_raw::<PersistentVolume>(
                client,
                &resolved_kind,
                name,
                raw_json,
                post_params,
            )
            .await
        }
        "StorageClass" => {
            replace_cluster_raw::<StorageClass>(
                client,
                &resolved_kind,
                name,
                raw_json,
                post_params,
            )
            .await
        }
        "ValidatingWebhookConfiguration" => {
            replace_cluster_raw::<ValidatingWebhookConfiguration>(
                client,
                &resolved_kind,
                name,
                raw_json,
                post_params,
            )
            .await
        }
        "MutatingWebhookConfiguration" => {
            replace_cluster_raw::<MutatingWebhookConfiguration>(
                client,
                &resolved_kind,
                name,
                raw_json,
                post_params,
            )
            .await
        }
        "ServiceAccount" => {
            replace_namespaced_raw::<ServiceAccount>(
                client,
                require_namespace()?,
                &resolved_kind,
                name,
                raw_json,
                post_params,
            )
            .await
        }
        "Role" => {
            replace_namespaced_raw::<Role>(
                client,
                require_namespace()?,
                &resolved_kind,
                name,
                raw_json,
                post_params,
            )
            .await
        }
        "RoleBinding" => {
            replace_namespaced_raw::<RoleBinding>(
                client,
                require_namespace()?,
                &resolved_kind,
                name,
                raw_json,
                post_params,
            )
            .await
        }
        "ClusterRole" => {
            replace_cluster_raw::<ClusterRole>(client, &resolved_kind, name, raw_json, post_params)
                .await
        }
        "ClusterRoleBinding" => {
            replace_cluster_raw::<ClusterRoleBinding>(
                client,
                &resolved_kind,
                name,
                raw_json,
                post_params,
            )
            .await
        }
        _ => Err(api_error(
            "Failure",
            format!("Unsupported apply resource kind: {kind}"),
            "BadRequest",
            400,
        )),
    }
}

pub fn is_creatable_resource_kind(kind: &str) -> bool {
    kind != "Node" && resolve_resource_scope(kind).is_some()
}

const CREATE_STRIPPED_METADATA_FIELDS: &[&str] = &[
    "uid",
    "resourceVersion",
    "generation",
    "creationTimestamp",
    "managedFields",
    "selfLink",
];

const CLONE_EXTRA_STRIPPED_METADATA_FIELDS: &[&str] = &[
    "deletionTimestamp",
    "deletionGracePeriodSeconds",
    "ownerReferences",
];

const CLONE_PVC_STRIPPED_ANNOTATIONS: &[&str] = &[
    "pv.kubernetes.io/bind-completed",
    "pv.kubernetes.io/bound-by-controller",
];

const CLONE_NAME_SUFFIX: &str = "-copy";
const CLONE_NAME_MAX_LEN: usize = 63;

fn sanitize_manifest_for_create(raw_json: &mut Value) {
    if let Some(root) = raw_json.as_object_mut() {
        root.remove("status");
        if let Some(meta) = root.get_mut("metadata").and_then(Value::as_object_mut) {
            for field in CREATE_STRIPPED_METADATA_FIELDS {
                meta.remove(*field);
            }
        }
    }
}

pub fn suggest_clone_name(source_name: &str) -> String {
    let trimmed = source_name.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    let max_base = CLONE_NAME_MAX_LEN.saturating_sub(CLONE_NAME_SUFFIX.len());
    let truncated: String = trimmed.chars().take(max_base).collect();
    let base = truncated.trim_end_matches(['-', '.']);
    if base.is_empty() {
        return "copy".to_string();
    }

    format!("{base}{CLONE_NAME_SUFFIX}")
}

pub fn prepare_manifest_for_clone(raw_json: &Value, kind: &str) -> Value {
    let mut cloned = raw_json.clone();
    sanitize_manifest_for_create(&mut cloned);

    let Some(root) = cloned.as_object_mut() else {
        return cloned;
    };

    if let Some(meta) = root.get_mut("metadata").and_then(Value::as_object_mut) {
        for field in CLONE_EXTRA_STRIPPED_METADATA_FIELDS {
            meta.remove(*field);
        }

        if let Some(source_name) = meta.get("name").and_then(Value::as_str) {
            let suggested = suggest_clone_name(source_name);
            meta.insert("name".to_string(), Value::String(suggested));
        }

        if kind == "PersistentVolumeClaim"
            && let Some(annotations) = meta.get_mut("annotations").and_then(Value::as_object_mut)
        {
            for key in CLONE_PVC_STRIPPED_ANNOTATIONS {
                annotations.remove(*key);
            }
        }
    }

    if kind == "ServiceAccount" {
        root.remove("secrets");
    }

    if let Some(spec) = root.get_mut("spec").and_then(Value::as_object_mut) {
        match kind {
            "Service" => {
                let is_headless = spec.get("clusterIP").and_then(Value::as_str) == Some("None");
                if !is_headless {
                    spec.remove("clusterIP");
                    spec.remove("clusterIPs");
                }
            }
            "Pod" => {
                spec.remove("nodeName");
            }
            "PersistentVolumeClaim" => {
                spec.remove("volumeName");
            }
            _ => {}
        }
    }

    cloned
}

async fn create_namespaced_raw<K>(
    client: &Client,
    namespace: &str,
    kind: &str,
    raw_json: Value,
    post_params: &PostParams,
) -> Result<Value, kube::Error>
where
    K: kube::Resource<Scope = k8s_openapi::NamespaceResourceScope, DynamicType = ()>
        + Clone
        + serde::de::DeserializeOwned
        + serde::Serialize
        + std::fmt::Debug,
{
    let api: Api<K> = Api::namespaced(client.clone(), namespace);
    let parsed: K = serde_json::from_value(raw_json).map_err(|e| {
        api_error(
            "Failure",
            format!("Failed to parse {kind}: {e}"),
            "BadRequest",
            400,
        )
    })?;
    let created = api.create(post_params, &parsed).await?;
    to_json_val(&created, kind)
}

async fn create_cluster_raw<K>(
    client: &Client,
    kind: &str,
    raw_json: Value,
    post_params: &PostParams,
) -> Result<Value, kube::Error>
where
    K: kube::Resource<Scope = k8s_openapi::ClusterResourceScope, DynamicType = ()>
        + Clone
        + serde::de::DeserializeOwned
        + serde::Serialize
        + std::fmt::Debug,
{
    let api: Api<K> = Api::all(client.clone());
    let parsed: K = serde_json::from_value(raw_json).map_err(|e| {
        api_error(
            "Failure",
            format!("Failed to parse {kind}: {e}"),
            "BadRequest",
            400,
        )
    })?;
    let created = api.create(post_params, &parsed).await?;
    to_json_val(&created, kind)
}

pub async fn create_resource(
    client: &Client,
    namespace: Option<&str>,
    kind: &str,
    raw_json: Value,
) -> Result<Value, kube::Error> {
    create_resource_with_params(client, namespace, kind, raw_json, &PostParams::default()).await
}

async fn create_resource_with_params(
    client: &Client,
    namespace: Option<&str>,
    kind: &str,
    mut raw_json: Value,
    post_params: &PostParams,
) -> Result<Value, kube::Error> {
    if !is_creatable_resource_kind(kind) {
        return Err(api_error(
            "Failure",
            format!("Unsupported create resource kind: {kind}"),
            "BadRequest",
            400,
        ));
    }

    if !raw_json.is_object() {
        return Err(api_error(
            "Failure",
            format!("Resource manifest must be a JSON object for {kind}"),
            "BadRequest",
            400,
        ));
    }

    let name = raw_json
        .get("metadata")
        .and_then(|m| m.get("name"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|n| !n.is_empty());
    if name.is_none() {
        return Err(api_error(
            "Failure",
            format!("Resource metadata.name is required for {kind}"),
            "BadRequest",
            400,
        ));
    }

    sanitize_manifest_for_create(&mut raw_json);

    let resolved_ns = namespace
        .map(str::trim)
        .filter(|ns| !ns.is_empty())
        .or_else(|| {
            raw_json
                .get("metadata")
                .and_then(|m| m.get("namespace"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|ns| !ns.is_empty())
        })
        .map(str::to_string);

    let require_namespace = || -> Result<&str, kube::Error> {
        resolved_ns.as_deref().ok_or_else(|| {
            api_error(
                "Failure",
                format!("Namespace is required for {kind}"),
                "BadRequest",
                400,
            )
        })
    };

    match kind {
        "Pod" => {
            create_namespaced_raw::<Pod>(client, require_namespace()?, kind, raw_json, post_params)
                .await
        }
        "Deployment" => {
            create_namespaced_raw::<Deployment>(
                client,
                require_namespace()?,
                kind,
                raw_json,
                post_params,
            )
            .await
        }
        "StatefulSet" => {
            create_namespaced_raw::<StatefulSet>(
                client,
                require_namespace()?,
                kind,
                raw_json,
                post_params,
            )
            .await
        }
        "DaemonSet" => {
            create_namespaced_raw::<DaemonSet>(
                client,
                require_namespace()?,
                kind,
                raw_json,
                post_params,
            )
            .await
        }
        "ReplicaSet" => {
            create_namespaced_raw::<ReplicaSet>(
                client,
                require_namespace()?,
                kind,
                raw_json,
                post_params,
            )
            .await
        }
        "Job" => {
            create_namespaced_raw::<Job>(client, require_namespace()?, kind, raw_json, post_params)
                .await
        }
        "CronJob" => {
            create_namespaced_raw::<CronJob>(
                client,
                require_namespace()?,
                kind,
                raw_json,
                post_params,
            )
            .await
        }
        "Service" => {
            create_namespaced_raw::<Service>(
                client,
                require_namespace()?,
                kind,
                raw_json,
                post_params,
            )
            .await
        }
        "ConfigMap" => {
            create_namespaced_raw::<ConfigMap>(
                client,
                require_namespace()?,
                kind,
                raw_json,
                post_params,
            )
            .await
        }
        "Secret" => {
            create_namespaced_raw::<Secret>(
                client,
                require_namespace()?,
                kind,
                raw_json,
                post_params,
            )
            .await
        }
        "PersistentVolumeClaim" => {
            create_namespaced_raw::<PersistentVolumeClaim>(
                client,
                require_namespace()?,
                kind,
                raw_json,
                post_params,
            )
            .await
        }
        "NetworkPolicy" => {
            create_namespaced_raw::<NetworkPolicy>(
                client,
                require_namespace()?,
                kind,
                raw_json,
                post_params,
            )
            .await
        }
        "Ingress" => {
            create_namespaced_raw::<Ingress>(
                client,
                require_namespace()?,
                kind,
                raw_json,
                post_params,
            )
            .await
        }
        "HorizontalPodAutoscaler" => {
            create_namespaced_raw::<HorizontalPodAutoscaler>(
                client,
                require_namespace()?,
                kind,
                raw_json,
                post_params,
            )
            .await
        }
        "ResourceQuota" => {
            create_namespaced_raw::<ResourceQuota>(
                client,
                require_namespace()?,
                kind,
                raw_json,
                post_params,
            )
            .await
        }
        "LimitRange" => {
            create_namespaced_raw::<LimitRange>(
                client,
                require_namespace()?,
                kind,
                raw_json,
                post_params,
            )
            .await
        }
        "Namespace" => create_cluster_raw::<Namespace>(client, kind, raw_json, post_params).await,
        "PersistentVolume" => {
            create_cluster_raw::<PersistentVolume>(client, kind, raw_json, post_params).await
        }
        "StorageClass" => {
            create_cluster_raw::<StorageClass>(client, kind, raw_json, post_params).await
        }
        "ValidatingWebhookConfiguration" => {
            create_cluster_raw::<ValidatingWebhookConfiguration>(
                client,
                kind,
                raw_json,
                post_params,
            )
            .await
        }
        "MutatingWebhookConfiguration" => {
            create_cluster_raw::<MutatingWebhookConfiguration>(
                client,
                kind,
                raw_json,
                post_params,
            )
            .await
        }
        "ServiceAccount" => {
            create_namespaced_raw::<ServiceAccount>(
                client,
                require_namespace()?,
                kind,
                raw_json,
                post_params,
            )
            .await
        }
        "Role" => {
            create_namespaced_raw::<Role>(
                client,
                require_namespace()?,
                kind,
                raw_json,
                post_params,
            )
            .await
        }
        "RoleBinding" => {
            create_namespaced_raw::<RoleBinding>(
                client,
                require_namespace()?,
                kind,
                raw_json,
                post_params,
            )
            .await
        }
        "ClusterRole" => create_cluster_raw::<ClusterRole>(client, kind, raw_json, post_params).await,
        "ClusterRoleBinding" => {
            create_cluster_raw::<ClusterRoleBinding>(client, kind, raw_json, post_params).await
        }
        _ => Err(api_error(
            "Failure",
            format!("Unsupported create resource kind: {kind}"),
            "BadRequest",
            400,
        )),
    }
}

pub async fn create_resource_with_timeout(
    client: &Client,
    namespace: Option<&str>,
    kind: &str,
    raw_json: Value,
) -> Result<(Value, String), String> {
    let created = tokio::time::timeout(
        RESOURCE_APPLY_TIMEOUT,
        create_resource(client, namespace, kind, raw_json),
    )
    .await
    .map_err(|_| {
        format!(
            "Timed out after {}s creating {kind}",
            RESOURCE_APPLY_TIMEOUT.as_secs()
        )
    })?
    .map_err(|e| format!("Failed to create {kind}: {e}"))?;

    let yaml = format_raw_resource_yaml(&created)?;
    Ok((created, yaml))
}

pub fn parse_resource_yaml(yaml_content: &str) -> Result<Value, String> {
    if yaml_content.trim().is_empty() {
        return Err("YAML content cannot be empty".to_string());
    }

    let parsed: Value =
        serde_yaml_ng::from_str(yaml_content).map_err(|e| format!("Invalid YAML: {e}"))?;

    if !parsed.is_object() {
        return Err("Parsed YAML must be a valid Kubernetes object".to_string());
    }

    Ok(parsed)
}

pub async fn apply_resource_with_timeout(
    client: &Client,
    namespace: Option<&str>,
    kind: &str,
    name: &str,
    raw_json: Value,
) -> Result<(Value, String), (String, bool)> {
    let updated = tokio::time::timeout(
        RESOURCE_APPLY_TIMEOUT,
        apply_resource(client, namespace, kind, name, raw_json),
    )
    .await
    .map_err(|_| {
        (
            format!(
                "Timed out after {}s applying {kind} '{name}'",
                RESOURCE_APPLY_TIMEOUT.as_secs()
            ),
            false,
        )
    })?
    .map_err(|e| {
        let is_conflict = is_conflict_error(&e);
        (format!("Failed to apply {kind} '{name}': {e}"), is_conflict)
    })?;

    let yaml = format_raw_resource_yaml(&updated).map_err(|e| (e, false))?;
    Ok((updated, yaml))
}

pub async fn dry_run_apply_resource_with_timeout(
    client: &Client,
    namespace: Option<&str>,
    kind: &str,
    name: &str,
    raw_json: Value,
) -> Result<YamlDiff, (String, bool)> {
    let trimmed_name = name.trim();
    if trimmed_name.is_empty() {
        return Err((format!("Resource name is required for {kind}"), false));
    }
    let resolved_kind = if kind == "Policy" {
        raw_json
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or(kind)
            .to_string()
    } else {
        kind.to_string()
    };
    if resolve_resource_scope(&resolved_kind).is_none() {
        return Err((format!("Unsupported apply resource kind: {kind}"), false));
    }

    let dry_run_params = dry_run_post_params();
    let dry_run_updated = tokio::time::timeout(
        RESOURCE_APPLY_TIMEOUT,
        apply_resource_with_params(client, namespace, kind, trimmed_name, raw_json, &dry_run_params),
    )
    .await
    .map_err(|_| {
        (
            format!(
                "Timed out after {}s running dry-run for {kind} '{trimmed_name}'",
                RESOURCE_APPLY_TIMEOUT.as_secs()
            ),
            false,
        )
    })?
    .map_err(|e| {
        let is_conflict = is_conflict_error(&e);
        (
            format!("Server-side dry-run failed for {kind} '{trimmed_name}': {e}"),
            is_conflict,
        )
    })?;

    let live = tokio::time::timeout(
        RESOURCE_YAML_FETCH_TIMEOUT,
        get_resource_raw(client, namespace, &resolved_kind, trimmed_name),
    )
    .await
    .map_err(|_| {
        (
            format!(
                "Timed out after {}s fetching live {kind} '{trimmed_name}'",
                RESOURCE_YAML_FETCH_TIMEOUT.as_secs()
            ),
            false,
        )
    })?
    .map_err(|e| {
        let is_conflict = is_conflict_error(&e);
        (
            format!("Failed to fetch live {kind} '{trimmed_name}': {e}"),
            is_conflict,
        )
    })?;

    compute_resource_dry_run_diff(&live, &dry_run_updated, false).map_err(|e| (e, false))
}

pub async fn dry_run_create_resource_with_timeout(
    client: &Client,
    namespace: Option<&str>,
    kind: &str,
    raw_json: Value,
) -> Result<YamlDiff, String> {
    let dry_run_params = dry_run_post_params();
    let dry_run_created = tokio::time::timeout(
        RESOURCE_APPLY_TIMEOUT,
        create_resource_with_params(client, namespace, kind, raw_json, &dry_run_params),
    )
    .await
    .map_err(|_| {
        format!(
            "Timed out after {}s running dry-run create for {kind}",
            RESOURCE_APPLY_TIMEOUT.as_secs()
        )
    })?
    .map_err(|e| format!("Server-side dry-run failed for {kind}: {e}"))?;

    compute_resource_dry_run_diff(&Value::Null, &dry_run_created, true)
}

pub fn format_raw_resource_yaml(value: &Value) -> Result<String, String> {
    serde_yaml_ng::to_string(value).map_err(|e| format!("Failed to format YAML: {e}"))
}

pub async fn fetch_resource_yaml(
    client: &Client,
    namespace: Option<&str>,
    kind: &str,
    name: &str,
) -> Result<String, String> {
    let raw = tokio::time::timeout(
        RESOURCE_YAML_FETCH_TIMEOUT,
        get_resource_raw(client, namespace, kind, name),
    )
    .await
    .map_err(|_| {
        format!(
            "Timed out after {}s fetching {kind} '{name}'",
            RESOURCE_YAML_FETCH_TIMEOUT.as_secs()
        )
    })?
    .map_err(|e| format!("Failed to fetch {kind} '{name}': {e}"))?;

    format_raw_resource_yaml(&raw)
}

pub fn format_event_yaml(event: &EventInfo) -> String {
    let payload = json!({
        "apiVersion": "v1",
        "kind": "Event",
        "metadata": {
            "name": if event.name.is_empty() { &event.uid } else { &event.name },
            "namespace": event.namespace,
            "uid": event.uid,
            "labels": event.labels,
            "annotations": event.annotations,
        },
        "type": event.r#type,
        "reason": event.reason,
        "message": event.message,
        "count": event.count,
        "firstTimestamp": event.first_seen,
        "lastTimestamp": event.last_seen,
        "source": {
            "component": event.source,
        },
        "involvedObject": {
            "kind": event.object_kind,
            "name": event.object_name,
            "namespace": event.namespace,
        }
    });

    format_raw_resource_yaml(&payload).unwrap_or_else(|e| format!("# Failed to format event: {e}\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn test_resolve_resource_scope_handles_namespaced_cluster_and_unknown_kinds() {
        assert_eq!(
            resolve_resource_scope("Deployment"),
            Some(ResourceApiScope::Namespaced)
        );
        assert_eq!(
            resolve_resource_scope("Pod"),
            Some(ResourceApiScope::Namespaced)
        );
        assert_eq!(
            resolve_resource_scope("Service"),
            Some(ResourceApiScope::Namespaced)
        );
        assert_eq!(
            resolve_resource_scope("Node"),
            Some(ResourceApiScope::ClusterScoped)
        );
        assert_eq!(
            resolve_resource_scope("Namespace"),
            Some(ResourceApiScope::ClusterScoped)
        );
        assert_eq!(
            resolve_resource_scope("PersistentVolume"),
            Some(ResourceApiScope::ClusterScoped)
        );
        assert_eq!(
            resolve_resource_scope("StorageClass"),
            Some(ResourceApiScope::ClusterScoped)
        );
        assert_eq!(
            resolve_resource_scope("CustomResourceDefinition"),
            Some(ResourceApiScope::ClusterScoped)
        );
        assert_eq!(
            default_api_version("CustomResourceDefinition"),
            "apiextensions.k8s.io/v1"
        );
        assert_eq!(resolve_resource_scope("UnknownKind"), None);
    }

    #[test]
    fn test_format_raw_resource_yaml_injects_expected_yaml_structure() {
        let value = json!({
            "apiVersion": "apps/v1",
            "kind": "Deployment",
            "metadata": {
                "name": "web",
                "namespace": "default"
            },
            "spec": {
                "replicas": 3
            }
        });

        let yaml = format_raw_resource_yaml(&value).expect("should format valid json to yaml");
        assert!(yaml.contains("apiVersion: apps/v1"));
        assert!(yaml.contains("kind: Deployment"));
        assert!(yaml.contains("metadata:"));
        assert!(yaml.contains("spec:"));
    }

    #[test]
    fn format_raw_resource_yaml_serializes_json_value_to_yaml() {
        let value = serde_json::json!({
            "apiVersion": "v1",
            "kind": "Pod",
            "metadata": { "name": "demo" }
        });

        let yaml = format_raw_resource_yaml(&value).expect("should serialize Pod JSON to YAML");
        assert!(yaml.contains("apiVersion: v1"));
        assert!(yaml.contains("kind: Pod"));
        assert!(yaml.contains("name: demo"));
    }

    #[test]
    fn test_format_event_yaml_formats_event_metadata_and_involved_object() {
        let mut labels = BTreeMap::new();
        labels.insert("app".to_string(), "web".to_string());
        let mut annotations = BTreeMap::new();
        annotations.insert("note".to_string(), "test".to_string());

        let event = EventInfo {
            uid: "evt-123".to_string(),
            name: "web-abc.12345".to_string(),
            time: "2m".to_string(),
            r#type: "Normal".to_string(),
            reason: "Scheduled".to_string(),
            object_name: "web-abc".to_string(),
            object_kind: "Pod".to_string(),
            message: "Successfully assigned default/web-abc to node-1".to_string(),
            namespace: "default".to_string(),
            source: "default-scheduler".to_string(),
            first_seen: "2026-01-01T00:00:00Z".to_string(),
            last_seen: "2026-01-01T00:01:00Z".to_string(),
            count: 1,
            labels,
            annotations,
        };

        let yaml = format_event_yaml(&event);
        assert!(yaml.contains("kind: Event"));
        assert!(yaml.contains("name: web-abc.12345"));
        assert!(yaml.contains("uid: evt-123"));
        assert!(yaml.contains("involvedObject:"));
        assert!(yaml.contains("reason: Scheduled"));
        assert!(yaml.contains("message: Successfully assigned default/web-abc to node-1"));
        assert!(yaml.contains("count: 1"));
        assert!(yaml.contains("labels:"));
        assert!(yaml.contains("app: web"));

        let mut unnamed = event;
        unnamed.name.clear();
        assert!(format_event_yaml(&unnamed).contains("name: evt-123"));
    }

    #[tokio::test]
    async fn test_get_resource_raw_rejects_unsupported_kind_and_missing_namespace() {
        let uri: http::Uri = "http://127.0.0.1:1".parse().expect("valid uri");
        let config = kube::Config::new(uri);
        let client = kube::Client::try_from(config).expect("valid dummy client");

        let unsupported = get_resource_raw(&client, Some("default"), "CustomThing", "foo").await;
        assert!(unsupported.is_err());
        let err_msg = unsupported.unwrap_err().to_string();
        assert!(
            err_msg.contains("Unsupported"),
            "unexpected error: {err_msg}"
        );

        let missing_ns = get_resource_raw(&client, None, "Deployment", "web").await;
        assert!(missing_ns.is_err());
        let err_msg_ns = missing_ns.unwrap_err().to_string();
        assert!(
            err_msg_ns.contains("Namespace") || err_msg_ns.contains("namespace"),
            "unexpected error: {err_msg_ns}"
        );

        let empty_ns = get_resource_raw(&client, Some("   "), "Deployment", "web").await;
        assert!(empty_ns.is_err());

        let empty_name = get_resource_raw(&client, Some("default"), "Deployment", "   ").await;
        assert!(empty_name.is_err());
    }

    #[test]
    fn test_is_conflict_error_matches_only_http_409() {
        let conflict = api_error("Failure", "conflict".to_string(), "Conflict", 409);
        assert!(is_conflict_error(&conflict));

        for code in [400, 403, 404, 422, 500] {
            let err = api_error("Failure", "other".to_string(), "Other", code);
            assert!(!is_conflict_error(&err), "code {code} should not be conflict");
        }
    }

    #[test]
    fn test_sync_resource_version_copies_non_empty_version() {
        let mut target = ObjectMeta {
            resource_version: Some("10".to_string()),
            ..Default::default()
        };
        let source = ObjectMeta {
            resource_version: Some("42".to_string()),
            ..Default::default()
        };
        sync_resource_version(&mut target, &source);
        assert_eq!(target.resource_version.as_deref(), Some("42"));

        let blank_source = ObjectMeta {
            resource_version: Some("   ".to_string()),
            ..Default::default()
        };
        sync_resource_version(&mut target, &blank_source);
        assert_eq!(target.resource_version.as_deref(), Some("42"));

        let none_source = ObjectMeta::default();
        sync_resource_version(&mut target, &none_source);
        assert_eq!(target.resource_version.as_deref(), Some("42"));
    }

    #[test]
    fn test_parse_resource_yaml_accepts_object_and_rejects_empty_scalar_or_sequence() {
        let valid = parse_resource_yaml("apiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: cfg\n")
            .expect("valid mapping YAML should parse");
        assert_eq!(valid["kind"], "ConfigMap");
        assert_eq!(valid["metadata"]["name"], "cfg");

        assert!(parse_resource_yaml("").is_err());
        assert!(parse_resource_yaml("   \n  ").is_err());
        assert!(parse_resource_yaml("just-a-scalar").is_err());
        assert!(parse_resource_yaml("- item1\n- item2\n").is_err());
        assert!(parse_resource_yaml("metadata: [unclosed").is_err());
    }

    #[tokio::test]
    async fn test_apply_resource_rejects_unsupported_kind_missing_namespace_and_invalid_json() {
        let uri: http::Uri = "http://127.0.0.1:1".parse().expect("valid uri");
        let config = kube::Config::new(uri);
        let client = kube::Client::try_from(config).expect("valid dummy client");

        let unsupported = apply_resource(
            &client,
            Some("default"),
            "CustomThing",
            "foo",
            json!({ "kind": "CustomThing" }),
        )
        .await;
        assert!(unsupported.is_err());
        assert!(unsupported.unwrap_err().to_string().contains("Unsupported"));

        let missing_ns = apply_resource(
            &client,
            None,
            "ConfigMap",
            "cfg",
            json!({ "apiVersion": "v1", "kind": "ConfigMap", "metadata": { "name": "cfg" } }),
        )
        .await;
        assert!(missing_ns.is_err());
        assert!(missing_ns.unwrap_err().to_string().contains("Namespace"));

        let empty_name = apply_resource(
            &client,
            Some("default"),
            "ConfigMap",
            "  ",
            json!({ "apiVersion": "v1", "kind": "ConfigMap" }),
        )
        .await;
        assert!(empty_name.is_err());

        let invalid_json = apply_resource(
            &client,
            Some("default"),
            "ConfigMap",
            "cfg",
            json!({ "metadata": "not-an-object" }),
        )
        .await;
        assert!(invalid_json.is_err());
        assert!(invalid_json.unwrap_err().to_string().contains("Failed to parse"));
    }

    #[test]
    fn test_is_creatable_resource_kind_accepts_21_kinds_and_rejects_node_and_unknown() {
        let creatable = [
            "Pod",
            "Deployment",
            "StatefulSet",
            "DaemonSet",
            "ReplicaSet",
            "Job",
            "CronJob",
            "Service",
            "Ingress",
            "NetworkPolicy",
            "HorizontalPodAutoscaler",
            "ConfigMap",
            "Secret",
            "PersistentVolumeClaim",
            "ResourceQuota",
            "LimitRange",
            "PersistentVolume",
            "StorageClass",
            "Namespace",
            "MutatingWebhookConfiguration",
            "ValidatingWebhookConfiguration",
        ];
        assert_eq!(creatable.len(), 21);
        for kind in creatable {
            assert!(
                is_creatable_resource_kind(kind),
                "expected {kind} to be creatable"
            );
        }

        assert!(!is_creatable_resource_kind("Node"));
        assert!(!is_creatable_resource_kind("Policy"));
        assert!(!is_creatable_resource_kind("UnknownKind"));
        assert!(!is_creatable_resource_kind(""));
    }

    #[tokio::test]
    async fn test_create_resource_rejects_unsupported_kind_node_missing_namespace_empty_name_and_non_object()
    {
        let uri: http::Uri = "http://127.0.0.1:1".parse().expect("valid uri");
        let config = kube::Config::new(uri);
        let client = kube::Client::try_from(config).expect("valid dummy client");

        let unsupported = create_resource(
            &client,
            Some("default"),
            "CustomThing",
            json!({ "kind": "CustomThing", "metadata": { "name": "foo" } }),
        )
        .await;
        assert!(unsupported.is_err());
        assert!(unsupported.unwrap_err().to_string().contains("Unsupported"));

        let node = create_resource(
            &client,
            None,
            "Node",
            json!({ "apiVersion": "v1", "kind": "Node", "metadata": { "name": "node-1" } }),
        )
        .await;
        assert!(node.is_err());
        assert!(node.unwrap_err().to_string().contains("Unsupported"));

        let non_object =
            create_resource(&client, Some("default"), "ConfigMap", json!(["not-obj"])).await;
        assert!(non_object.is_err());
        assert!(non_object.unwrap_err().to_string().contains("object"));

        let empty_name = create_resource(
            &client,
            Some("default"),
            "ConfigMap",
            json!({ "apiVersion": "v1", "kind": "ConfigMap", "metadata": { "name": "   " } }),
        )
        .await;
        assert!(empty_name.is_err());
        assert!(empty_name.unwrap_err().to_string().contains("name"));

        let missing_ns = create_resource(
            &client,
            None,
            "ConfigMap",
            json!({ "apiVersion": "v1", "kind": "ConfigMap", "metadata": { "name": "cfg" } }),
        )
        .await;
        assert!(missing_ns.is_err());
        assert!(missing_ns.unwrap_err().to_string().contains("Namespace"));

        let invalid_payload = create_resource(
            &client,
            Some("default"),
            "ConfigMap",
            json!({
                "apiVersion": "v1",
                "kind": "ConfigMap",
                "metadata": { "name": "cfg", "labels": "not-a-map" }
            }),
        )
        .await;
        assert!(invalid_payload.is_err());
        assert!(invalid_payload
            .unwrap_err()
            .to_string()
            .contains("Failed to parse"));
    }

    #[test]
    fn test_sanitize_manifest_for_create_strips_server_metadata_and_status() {
        let mut manifest = json!({
            "apiVersion": "v1",
            "kind": "ConfigMap",
            "metadata": {
                "name": "cfg",
                "namespace": "default",
                "uid": "123",
                "resourceVersion": "42",
                "generation": 2,
                "creationTimestamp": "2026-01-01T00:00:00Z",
                "managedFields": [],
                "selfLink": "/api/v1/namespaces/default/configmaps/cfg",
                "labels": { "app": "demo" }
            },
            "status": { "phase": "Active" },
            "data": { "k": "v" }
        });

        sanitize_manifest_for_create(&mut manifest);
        assert!(manifest.get("status").is_none());
        let meta = manifest["metadata"].as_object().expect("metadata object");
        assert_eq!(meta.get("name").and_then(Value::as_str), Some("cfg"));
        assert_eq!(meta.get("namespace").and_then(Value::as_str), Some("default"));
        assert!(meta.get("labels").is_some());
        for stripped in [
            "uid",
            "resourceVersion",
            "generation",
            "creationTimestamp",
            "managedFields",
            "selfLink",
        ] {
            assert!(meta.get(stripped).is_none(), "{stripped} should be stripped");
        }
    }

    #[test]
    fn test_suggest_clone_name_appends_copy_and_respects_length_limit() {
        assert_eq!(suggest_clone_name("nginx"), "nginx-copy");
        assert_eq!(suggest_clone_name("  api-server  "), "api-server-copy");
        assert_eq!(suggest_clone_name(""), "");

        let exact_63 = "a".repeat(63);
        let suggested_63 = suggest_clone_name(&exact_63);
        assert!(suggested_63.len() <= 63);
        assert!(suggested_63.ends_with("-copy"));
        assert!(!suggested_63.ends_with("--copy"));

        // Truncation landing on a hyphen must strip trailing hyphens before appending -copy
        let hyphen_boundary = format!("{}-tail", "a".repeat(57));
        let suggested_boundary = suggest_clone_name(&hyphen_boundary);
        assert!(suggested_boundary.len() <= 63);
        assert_eq!(suggested_boundary, format!("{}-copy", "a".repeat(57)));

        let over_63 = format!("{}-extra-long-name", "b".repeat(60));
        let suggested_over = suggest_clone_name(&over_63);
        assert!(suggested_over.len() <= 63);
        assert!(suggested_over.ends_with("-copy"));
    }

    #[test]
    fn test_prepare_manifest_for_clone_strips_server_managed_and_kind_specific_fields() {
        // 1. Deployment: strips status & all server-managed metadata fields, preserves labels/spec
        let deployment = json!({
            "apiVersion": "apps/v1",
            "kind": "Deployment",
            "metadata": {
                "name": "web",
                "namespace": "prod",
                "uid": "uid-123",
                "resourceVersion": "99",
                "generation": 4,
                "creationTimestamp": "2026-01-01T00:00:00Z",
                "managedFields": [{"manager": "kubectl"}],
                "selfLink": "/apis/apps/v1/namespaces/prod/deployments/web",
                "deletionTimestamp": "2026-01-02T00:00:00Z",
                "deletionGracePeriodSeconds": 30,
                "ownerReferences": [{"kind": "HelmRelease", "name": "rel"}],
                "labels": { "app": "web" }
            },
            "spec": { "replicas": 3 },
            "status": { "readyReplicas": 3 }
        });

        let cloned_dep = prepare_manifest_for_clone(&deployment, "Deployment");
        assert!(cloned_dep.get("status").is_none());
        let meta = cloned_dep["metadata"].as_object().expect("metadata");
        assert_eq!(meta.get("name").and_then(Value::as_str), Some("web-copy"));
        assert_eq!(meta.get("namespace").and_then(Value::as_str), Some("prod"));
        assert_eq!(meta["labels"]["app"], "web");
        assert_eq!(cloned_dep["spec"]["replicas"], 3);
        for stripped in [
            "uid",
            "resourceVersion",
            "generation",
            "creationTimestamp",
            "managedFields",
            "selfLink",
            "deletionTimestamp",
            "deletionGracePeriodSeconds",
            "ownerReferences",
        ] {
            assert!(meta.get(stripped).is_none(), "{stripped} should be stripped");
        }

        // 2. Service (ClusterIP): strips clusterIP and clusterIPs
        let svc = json!({
            "apiVersion": "v1",
            "kind": "Service",
            "metadata": { "name": "api", "namespace": "default" },
            "spec": {
                "type": "ClusterIP",
                "clusterIP": "10.96.0.10",
                "clusterIPs": ["10.96.0.10"],
                "ports": [{ "port": 80 }]
            }
        });
        let cloned_svc = prepare_manifest_for_clone(&svc, "Service");
        assert_eq!(cloned_svc["metadata"]["name"], "api-copy");
        assert!(cloned_svc["spec"].get("clusterIP").is_none());
        assert!(cloned_svc["spec"].get("clusterIPs").is_none());
        assert_eq!(cloned_svc["spec"]["ports"][0]["port"], 80);

        // 3. Service (Headless): preserves clusterIP: "None"
        let headless_svc = json!({
            "apiVersion": "v1",
            "kind": "Service",
            "metadata": { "name": "db-headless", "namespace": "default" },
            "spec": {
                "clusterIP": "None",
                "clusterIPs": ["None"]
            }
        });
        let cloned_headless = prepare_manifest_for_clone(&headless_svc, "Service");
        assert_eq!(cloned_headless["spec"]["clusterIP"], "None");
        assert_eq!(cloned_headless["spec"]["clusterIPs"][0], "None");

        // 4. Pod: strips spec.nodeName
        let pod = json!({
            "apiVersion": "v1",
            "kind": "Pod",
            "metadata": { "name": "worker-1", "namespace": "default" },
            "spec": {
                "nodeName": "node-1",
                "containers": [{ "name": "app", "image": "nginx" }]
            }
        });
        let cloned_pod = prepare_manifest_for_clone(&pod, "Pod");
        assert_eq!(cloned_pod["metadata"]["name"], "worker-1-copy");
        assert!(cloned_pod["spec"].get("nodeName").is_none());
        assert_eq!(cloned_pod["spec"]["containers"][0]["name"], "app");

        // 5. PersistentVolumeClaim: strips spec.volumeName and bind annotations
        let pvc = json!({
            "apiVersion": "v1",
            "kind": "PersistentVolumeClaim",
            "metadata": {
                "name": "data",
                "namespace": "default",
                "annotations": {
                    "pv.kubernetes.io/bind-completed": "yes",
                    "pv.kubernetes.io/bound-by-controller": "yes",
                    "custom.io/keep": "true"
                }
            },
            "spec": {
                "volumeName": "pv-1",
                "accessModes": ["ReadWriteOnce"]
            }
        });
        let cloned_pvc = prepare_manifest_for_clone(&pvc, "PersistentVolumeClaim");
        assert_eq!(cloned_pvc["metadata"]["name"], "data-copy");
        assert!(cloned_pvc["spec"].get("volumeName").is_none());
        assert_eq!(cloned_pvc["spec"]["accessModes"][0], "ReadWriteOnce");
        let ann = cloned_pvc["metadata"]["annotations"]
            .as_object()
            .expect("annotations");
        assert!(ann.get("pv.kubernetes.io/bind-completed").is_none());
        assert!(ann.get("pv.kubernetes.io/bound-by-controller").is_none());
        assert_eq!(ann.get("custom.io/keep").and_then(Value::as_str), Some("true"));
    }

    #[test]
    fn test_dry_run_post_params_enables_dry_run() {
        let params = dry_run_post_params();
        assert!(params.dry_run);
    }

    #[test]
    fn test_compute_resource_dry_run_diff_strips_volatile_fields() {
        let live = json!({
            "apiVersion": "apps/v1",
            "kind": "Deployment",
            "metadata": {
                "name": "nginx",
                "namespace": "default",
                "uid": "uid-1",
                "resourceVersion": "100",
                "generation": 1,
                "creationTimestamp": "2026-01-01T00:00:00Z",
                "managedFields": [{ "manager": "kubectl" }]
            },
            "spec": { "replicas": 2 },
            "status": { "readyReplicas": 2 }
        });
        let proposed = json!({
            "apiVersion": "apps/v1",
            "kind": "Deployment",
            "metadata": {
                "name": "nginx",
                "namespace": "default",
                "uid": "uid-2",
                "resourceVersion": "101",
                "generation": 2,
                "creationTimestamp": "2026-01-02T00:00:00Z",
                "managedFields": [{ "manager": "orbit" }]
            },
            "spec": { "replicas": 2 },
            "status": { "readyReplicas": 1 }
        });
        let diff = compute_resource_dry_run_diff(&live, &proposed, false).expect("diff");
        assert_eq!(diff.added_count, 0);
        assert_eq!(diff.removed_count, 0);
        assert!(!diff.is_create);

        let create_diff = compute_resource_dry_run_diff(&Value::Null, &proposed, true).expect("create diff");
        assert!(create_diff.is_create);
        assert!(create_diff.added_count > 0);
        assert_eq!(create_diff.removed_count, 0);
    }

    #[tokio::test]
    async fn test_dry_run_apply_rejects_empty_name_and_unsupported_kind() {
        let uri: http::Uri = "http://127.0.0.1:1".parse().expect("valid uri");
        let config = kube::Config::new(uri);
        let client = kube::Client::try_from(config).expect("valid dummy client");

        let empty_name = dry_run_apply_resource_with_timeout(
            &client,
            Some("default"),
            "ConfigMap",
            "  ",
            json!({ "apiVersion": "v1", "kind": "ConfigMap" }),
        )
        .await;
        assert!(empty_name.is_err());
        assert!(empty_name.unwrap_err().0.contains("name is required"));

        let unsupported = dry_run_apply_resource_with_timeout(
            &client,
            Some("default"),
            "UnknownKind",
            "foo",
            json!({ "kind": "UnknownKind" }),
        )
        .await;
        assert!(unsupported.is_err());
        assert!(unsupported.unwrap_err().0.contains("Unsupported"));
    }

    #[test]
    fn test_prepare_manifest_for_clone_strips_service_account_secrets() {
        let sa = json!({
            "apiVersion": "v1",
            "kind": "ServiceAccount",
            "metadata": {
                "name": "deployer",
                "namespace": "prod",
                "uid": "sa-uid-1",
                "resourceVersion": "42"
            },
            "secrets": [{ "name": "deployer-token-abc" }],
            "imagePullSecrets": [{ "name": "regcred" }],
            "automountServiceAccountToken": false
        });
        let cloned = prepare_manifest_for_clone(&sa, "ServiceAccount");
        assert!(cloned.get("secrets").is_none());
        assert!(cloned.get("imagePullSecrets").is_some());
        assert_eq!(
            cloned["metadata"]["name"].as_str(),
            Some("deployer-copy")
        );
    }
}
