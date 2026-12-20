use std::time::Duration;

use k8s_openapi::api::apps::v1::{
    ControllerRevision, DaemonSet, Deployment, ReplicaSet, StatefulSet,
};
use kube::api::{ListParams, Patch, PatchParams};
use kube::{Api, Client};
use serde::{Deserialize, Serialize};

use crate::kubernetes::models::ContainerImageInfo;
use crate::kubernetes::namespaces::format_age;
use crate::kubernetes::workloads::{format_mutation_result, WORKLOAD_MUTATION_TIMEOUT};
use crate::kubernetes::yaml_diff::{compute_yaml_diff, YamlDiff};

pub const REVISION_ANNOTATION: &str = "deployment.kubernetes.io/revision";
pub const CHANGE_CAUSE_ANNOTATION: &str = "kubernetes.io/change-cause";
pub const POD_TEMPLATE_HASH_LABEL: &str = "pod-template-hash";
const ROLLOUT_FETCH_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RolloutRevisionSourceKind {
    ReplicaSet,
    ControllerRevision,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RolloutRevisionInfo {
    pub revision: i64,
    pub source_kind: RolloutRevisionSourceKind,
    pub source_name: String,
    pub age: String,
    pub is_current: bool,
    pub replicas: Option<i32>,
    pub images: Vec<String>,
    pub containers: Vec<ContainerImageInfo>,
    pub change_cause: Option<String>,
    /// Canonical YAML serialization of the revision's pod template (or ControllerRevision data)
    /// used to compute rollback diffs without an extra round-trip.
    pub template_yaml: String,
    /// Raw JSON patch payload to apply on rollback:
    /// - Deployment: `spec.template` object (with `pod-template-hash` stripped from labels)
    /// - StatefulSet / DaemonSet: `ControllerRevision.data` object
    pub rollback_patch: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RolloutHistorySnapshot {
    pub kind: String,
    pub namespace: String,
    pub name: String,
    pub current_revision: Option<i64>,
    pub paused: bool,
    pub supports_pause: bool,
    pub current_template_yaml: String,
    /// Sorted descending by `revision` (newest first).
    pub revisions: Vec<RolloutRevisionInfo>,
}

pub fn build_pause_patch(paused: bool) -> serde_json::Value {
    serde_json::json!({ "spec": { "paused": paused } })
}

pub fn strip_pod_template_hash(template: &mut serde_json::Value) {
    let Some(metadata) = template.get_mut("metadata").and_then(|v| v.as_object_mut()) else {
        return;
    };
    let should_remove_labels = metadata
        .get_mut("labels")
        .and_then(|v| v.as_object_mut())
        .map(|labels| {
            labels.remove(POD_TEMPLATE_HASH_LABEL);
            labels.is_empty()
        })
        .unwrap_or(false);
    if should_remove_labels {
        metadata.remove("labels");
    }
}

pub fn build_deployment_rollback_patch(
    target_template: &serde_json::Value,
    change_cause: Option<&str>,
) -> serde_json::Value {
    let mut cleaned = target_template.clone();
    strip_pod_template_hash(&mut cleaned);
    let cause_value = change_cause
        .map(|s| serde_json::Value::String(s.to_string()))
        .unwrap_or(serde_json::Value::Null);
    serde_json::json!({
        "metadata": {
            "annotations": {
                CHANGE_CAUSE_ANNOTATION: cause_value
            }
        },
        "spec": {
            "template": cleaned
        }
    })
}

pub fn compute_rollback_diff(current_template_yaml: &str, target_template_yaml: &str) -> YamlDiff {
    compute_yaml_diff(current_template_yaml, target_template_yaml, false)
}

fn serialize_template_yaml(value: &serde_json::Value) -> String {
    serde_yaml_ng::to_string(value).unwrap_or_default()
}

fn extract_containers_from_template_value(
    template: &serde_json::Value,
) -> (Vec<String>, Vec<ContainerImageInfo>) {
    let mut images = Vec::new();
    let mut containers = Vec::new();
    let Some(list) = template
        .pointer("/spec/containers")
        .and_then(|v| v.as_array())
    else {
        return (images, containers);
    };
    for item in list {
        let name = item
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let image = item
            .get("image")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        if !image.is_empty() {
            images.push(image.clone());
        }
        containers.push(ContainerImageInfo { name, image });
    }
    (images, containers)
}

fn owned_by_uid(
    owner_refs: Option<&[k8s_openapi::apimachinery::pkg::apis::meta::v1::OwnerReference]>,
    uid: &str,
) -> bool {
    owner_refs
        .map(|refs| refs.iter().any(|r| r.uid == uid))
        .unwrap_or(false)
}

fn parse_revision_annotation(
    annotations: Option<&std::collections::BTreeMap<String, String>>,
) -> Option<i64> {
    annotations
        .and_then(|a| a.get(REVISION_ANNOTATION))
        .and_then(|s| s.parse::<i64>().ok())
}

pub fn extract_deployment_revisions(
    deployment: &Deployment,
    replicasets: &[ReplicaSet],
) -> RolloutHistorySnapshot {
    let name = deployment.metadata.name.clone().unwrap_or_default();
    let namespace = deployment.metadata.namespace.clone().unwrap_or_default();
    let uid = deployment.metadata.uid.as_deref();
    let current_revision = parse_revision_annotation(deployment.metadata.annotations.as_ref());
    let paused = deployment
        .spec
        .as_ref()
        .and_then(|s| s.paused)
        .unwrap_or(false);

    let mut current_template = deployment
        .spec
        .as_ref()
        .and_then(|s| serde_json::to_value(&s.template).ok())
        .unwrap_or_else(|| serde_json::json!({}));
    strip_pod_template_hash(&mut current_template);
    let current_template_yaml = serialize_template_yaml(&current_template);

    let mut revisions = Vec::new();
    for rs in replicasets {
        let matches_owner = match uid {
            Some(owner_uid) => owned_by_uid(rs.metadata.owner_references.as_deref(), owner_uid),
            None => false,
        };
        if !matches_owner {
            continue;
        }
        let Some(revision) = parse_revision_annotation(rs.metadata.annotations.as_ref()) else {
            continue;
        };
        let mut template_value = rs
            .spec
            .as_ref()
            .and_then(|s| s.template.as_ref())
            .and_then(|t| serde_json::to_value(t).ok())
            .unwrap_or_else(|| serde_json::json!({}));
        strip_pod_template_hash(&mut template_value);
        let (images, containers) = extract_containers_from_template_value(&template_value);
        let change_cause = rs
            .metadata
            .annotations
            .as_ref()
            .and_then(|a| a.get(CHANGE_CAUSE_ANNOTATION))
            .cloned();

        revisions.push(RolloutRevisionInfo {
            revision,
            source_kind: RolloutRevisionSourceKind::ReplicaSet,
            source_name: rs.metadata.name.clone().unwrap_or_default(),
            age: format_age(&rs.metadata.creation_timestamp),
            is_current: current_revision == Some(revision),
            replicas: rs.status.as_ref().map(|s| s.replicas),
            images,
            containers,
            change_cause,
            template_yaml: serialize_template_yaml(&template_value),
            rollback_patch: template_value,
        });
    }

    revisions.sort_by_key(|b| std::cmp::Reverse(b.revision));

    RolloutHistorySnapshot {
        kind: "Deployment".to_string(),
        namespace,
        name,
        current_revision,
        paused,
        supports_pause: true,
        current_template_yaml,
        revisions,
    }
}

pub fn extract_controller_revisions(
    kind: &str,
    uid: Option<&str>,
    name: &str,
    namespace: &str,
    current_revision_name: Option<&str>,
    current_template_yaml: String,
    revisions: &[ControllerRevision],
) -> RolloutHistorySnapshot {
    let mut items = Vec::new();
    let mut current_revision = None;

    for rev in revisions {
        let matches_owner = match uid {
            Some(owner_uid) => owned_by_uid(rev.metadata.owner_references.as_deref(), owner_uid),
            None => false,
        };
        if !matches_owner {
            continue;
        }
        let rev_name = rev.metadata.name.clone().unwrap_or_default();
        let is_current = current_revision_name
            .map(|cur| cur == rev_name)
            .unwrap_or(false);
        if is_current {
            current_revision = Some(rev.revision);
        }

        let data_value = rev
            .data
            .as_ref()
            .map(|raw| raw.0.clone())
            .unwrap_or_else(|| serde_json::json!({}));
        let template_value = data_value
            .pointer("/spec/template")
            .unwrap_or(&data_value);
        let (images, containers) = extract_containers_from_template_value(template_value);
        let change_cause = rev
            .metadata
            .annotations
            .as_ref()
            .and_then(|a| a.get(CHANGE_CAUSE_ANNOTATION))
            .cloned();

        items.push(RolloutRevisionInfo {
            revision: rev.revision,
            source_kind: RolloutRevisionSourceKind::ControllerRevision,
            source_name: rev_name,
            age: format_age(&rev.metadata.creation_timestamp),
            is_current,
            replicas: None,
            images,
            containers,
            change_cause,
            template_yaml: serialize_template_yaml(template_value),
            rollback_patch: data_value,
        });
    }

    items.sort_by_key(|b| std::cmp::Reverse(b.revision));
    if current_revision.is_none() {
        current_revision = items.iter().find(|r| r.is_current).map(|r| r.revision);
    }

    RolloutHistorySnapshot {
        kind: kind.to_string(),
        namespace: namespace.to_string(),
        name: name.to_string(),
        current_revision,
        paused: false,
        supports_pause: false,
        current_template_yaml,
        revisions: items,
    }
}

fn format_fetch_result<T>(
    res: Result<Result<T, kube::Error>, tokio::time::error::Elapsed>,
    timeout_msg: &str,
) -> Result<T, String> {
    match res {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(kube::Error::Api(api_err))) => Err(api_err.message),
        Ok(Err(err)) => Err(err.to_string()),
        Err(_) => Err(timeout_msg.to_string()),
    }
}

async fn fetch_rollout_history_inner(
    client: &Client,
    namespace: &str,
    kind: &str,
    name: &str,
) -> Result<RolloutHistorySnapshot, String> {
    let timeout_msg = format!(
        "Timed out fetching rollout history for {} '{}/{}' after 10s",
        kind, namespace, name
    );
    match kind {
        "Deployment" => {
            let dep_api: Api<Deployment> = Api::namespaced(client.clone(), namespace);
            let rs_api: Api<ReplicaSet> = Api::namespaced(client.clone(), namespace);
            let dep = format_fetch_result(
                tokio::time::timeout(ROLLOUT_FETCH_TIMEOUT, dep_api.get(name)).await,
                &timeout_msg,
            )?;
            let rs_list = format_fetch_result(
                tokio::time::timeout(ROLLOUT_FETCH_TIMEOUT, rs_api.list(&ListParams::default()))
                    .await,
                &timeout_msg,
            )?;
            Ok(extract_deployment_revisions(&dep, &rs_list.items))
        }
        "StatefulSet" => {
            let sts_api: Api<StatefulSet> = Api::namespaced(client.clone(), namespace);
            let cr_api: Api<ControllerRevision> = Api::namespaced(client.clone(), namespace);
            let sts = format_fetch_result(
                tokio::time::timeout(ROLLOUT_FETCH_TIMEOUT, sts_api.get(name)).await,
                &timeout_msg,
            )?;
            let cr_list = format_fetch_result(
                tokio::time::timeout(ROLLOUT_FETCH_TIMEOUT, cr_api.list(&ListParams::default()))
                    .await,
                &timeout_msg,
            )?;
            let mut template_val = sts
                .spec
                .as_ref()
                .and_then(|s| serde_json::to_value(&s.template).ok())
                .unwrap_or_else(|| serde_json::json!({}));
            strip_pod_template_hash(&mut template_val);
            let current_rev_name = sts
                .status
                .as_ref()
                .and_then(|s| s.current_revision.as_deref());
            Ok(extract_controller_revisions(
                "StatefulSet",
                sts.metadata.uid.as_deref(),
                name,
                namespace,
                current_rev_name,
                serialize_template_yaml(&template_val),
                &cr_list.items,
            ))
        }
        "DaemonSet" => {
            let ds_api: Api<DaemonSet> = Api::namespaced(client.clone(), namespace);
            let cr_api: Api<ControllerRevision> = Api::namespaced(client.clone(), namespace);
            let ds = format_fetch_result(
                tokio::time::timeout(ROLLOUT_FETCH_TIMEOUT, ds_api.get(name)).await,
                &timeout_msg,
            )?;
            let cr_list = format_fetch_result(
                tokio::time::timeout(ROLLOUT_FETCH_TIMEOUT, cr_api.list(&ListParams::default()))
                    .await,
                &timeout_msg,
            )?;
            let mut template_val = ds
                .spec
                .as_ref()
                .and_then(|s| serde_json::to_value(&s.template).ok())
                .unwrap_or_else(|| serde_json::json!({}));
            strip_pod_template_hash(&mut template_val);
            Ok(extract_controller_revisions(
                "DaemonSet",
                ds.metadata.uid.as_deref(),
                name,
                namespace,
                None,
                serialize_template_yaml(&template_val),
                &cr_list.items,
            ))
        }
        other => Err(format!(
            "Rollout history is not supported for kind '{}'",
            other
        )),
    }
}

pub async fn execute_fetch_rollout_history(
    client: &Client,
    namespace: &str,
    kind: &str,
    name: &str,
) -> Result<RolloutHistorySnapshot, String> {
    fetch_rollout_history_inner(client, namespace, kind, name).await
}

pub async fn execute_set_deployment_paused(
    client: &Client,
    namespace: &str,
    name: &str,
    paused: bool,
) -> Result<(), String> {
    let api: Api<Deployment> = Api::namespaced(client.clone(), namespace);
    let patch = build_pause_patch(paused);
    let params = PatchParams::default();
    let res = tokio::time::timeout(
        WORKLOAD_MUTATION_TIMEOUT,
        api.patch(name, &params, &Patch::Merge(&patch)),
    )
    .await;
    let action = if paused { "pausing" } else { "resuming" };
    format_mutation_result(
        res.map(|r| r.map(|_| ())),
        &format!(
            "Timed out {} Deployment '{}/{}' after 15s",
            action, namespace, name
        ),
    )
}

pub async fn execute_rollback_workload(
    client: &Client,
    namespace: &str,
    kind: &str,
    name: &str,
    revision: i64,
    rollback_patch: serde_json::Value,
    change_cause: Option<String>,
) -> Result<(), String> {
    let params = PatchParams::default();
    let timeout_msg = format!(
        "Timed out rolling back {} '{}/{}' to revision #{} after 15s",
        kind, namespace, name, revision
    );
    match kind {
        "Deployment" => {
            let api: Api<Deployment> = Api::namespaced(client.clone(), namespace);
            let patch = build_deployment_rollback_patch(&rollback_patch, change_cause.as_deref());
            let res = tokio::time::timeout(
                WORKLOAD_MUTATION_TIMEOUT,
                api.patch(name, &params, &Patch::Merge(&patch)),
            )
            .await;
            format_mutation_result(res.map(|r| r.map(|_| ())), &timeout_msg)
        }
        "StatefulSet" => {
            let api: Api<StatefulSet> = Api::namespaced(client.clone(), namespace);
            let res = tokio::time::timeout(
                WORKLOAD_MUTATION_TIMEOUT,
                api.patch(name, &params, &Patch::Merge(&rollback_patch)),
            )
            .await;
            format_mutation_result(res.map(|r| r.map(|_| ())), &timeout_msg)
        }
        "DaemonSet" => {
            let api: Api<DaemonSet> = Api::namespaced(client.clone(), namespace);
            let res = tokio::time::timeout(
                WORKLOAD_MUTATION_TIMEOUT,
                api.patch(name, &params, &Patch::Merge(&rollback_patch)),
            )
            .await;
            format_mutation_result(res.map(|r| r.map(|_| ())), &timeout_msg)
        }
        other => Err(format!("Rollback is not supported for kind '{}'", other)),
    }
}

#[cfg(test)]
#[path = "tests/rollouts.rs"]
mod tests;
