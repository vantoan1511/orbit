use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use futures_util::future::join_all;
use k8s_openapi::api::core::v1::{ConfigMap, Secret};
use k8s_openapi::apimachinery::pkg::apis::meta::v1::Time;
use kube::api::{Api, ListParams};
use kube::Client;
use tracing::{debug, warn};

use crate::helm::codec::{decode_release_payload, parse_release_name_and_revision};
use crate::helm::values::{coalesce_values, format_values_yaml};
use crate::helm::{
    HelmError, HelmReleaseDetail, HelmReleaseSummary, HelmRevisionInfo, HelmStorageDriver,
    HELM_FETCH_TIMEOUT, HELM_RELEASE_LABEL_SELECTOR,
};
use crate::kubernetes::namespaces::format_age;

/// Normalized representation of a single Helm storage Secret or ConfigMap object.
#[derive(Debug, Clone)]
pub struct RawHelmStorageObject {
    pub object_name: String,
    pub namespace: String,
    pub release_name: String,
    pub revision: i64,
    pub driver: HelmStorageDriver,
    pub payload: Vec<u8>,
}

/// Classifies a `kube::Error` into a typed `HelmError`.
pub fn classify_helm_error(err: kube::Error) -> HelmError {
    match &err {
        kube::Error::Api(api_err) if api_err.code == 403 || api_err.reason == "Forbidden" => {
            HelmError::Forbidden(format!(
                "Access forbidden (HTTP 403): {}",
                api_err.message
            ))
        }
        kube::Error::Api(api_err) if api_err.code == 404 || api_err.reason == "NotFound" => {
            HelmError::NotFound(format!("Resource not found: {}", api_err.message))
        }
        _ => HelmError::Api(err.to_string()),
    }
}

/// Lists all Helm v3 releases across the cluster or the specified namespaces.
pub async fn list_helm_releases(
    client: &Client,
    namespaces: Option<&[String]>,
) -> Result<Vec<HelmReleaseSummary>, HelmError> {
    let scoped_namespaces: Vec<&str> = namespaces
        .map(|list| {
            list.iter()
                .map(String::as_str)
                .filter(|ns| !ns.trim().is_empty())
                .collect()
        })
        .unwrap_or_default();

    let (secrets_res, configmaps_res) = if scoped_namespaces.is_empty() {
        let params = ListParams::default().labels(HELM_RELEASE_LABEL_SELECTOR);
        let secret_api = Api::<Secret>::all(client.clone());
        let cm_api = Api::<ConfigMap>::all(client.clone());
        let secret_fut = tokio::time::timeout(HELM_FETCH_TIMEOUT, secret_api.list(&params));
        let cm_fut = tokio::time::timeout(HELM_FETCH_TIMEOUT, cm_api.list(&params));
        let (s_res, c_res) = tokio::join!(secret_fut, cm_fut);
        (
            flatten_secret_list_result(s_res),
            flatten_configmap_list_result(c_res),
        )
    } else {
        let params = ListParams::default().labels(HELM_RELEASE_LABEL_SELECTOR);
        let secret_futs = scoped_namespaces.iter().map(|ns| {
            let api = Api::<Secret>::namespaced(client.clone(), ns);
            let p = params.clone();
            async move {
                flatten_secret_list_result(tokio::time::timeout(HELM_FETCH_TIMEOUT, api.list(&p)).await)
            }
        });
        let cm_futs = scoped_namespaces.iter().map(|ns| {
            let api = Api::<ConfigMap>::namespaced(client.clone(), ns);
            let p = params.clone();
            async move {
                flatten_configmap_list_result(
                    tokio::time::timeout(HELM_FETCH_TIMEOUT, api.list(&p)).await,
                )
            }
        });
        let (s_results, c_results) = tokio::join!(join_all(secret_futs), join_all(cm_futs));
        (merge_storage_results(s_results), merge_storage_results(c_results))
    };

    let objects = combine_driver_objects(secrets_res, configmaps_res)?;
    Ok(summaries_from_storage_objects(&objects))
}

/// Loads full detail (overview, notes, user & computed values, manifest, and revision history)
/// for a single Helm release, optionally targeting a specific historical revision.
pub async fn get_helm_release_detail(
    client: &Client,
    namespace: &str,
    name: &str,
    revision: Option<i64>,
) -> Result<HelmReleaseDetail, HelmError> {
    let selector = format!("{HELM_RELEASE_LABEL_SELECTOR},name={name}");
    let params = ListParams::default().labels(&selector);
    let secret_api = Api::<Secret>::namespaced(client.clone(), namespace);
    let cm_api = Api::<ConfigMap>::namespaced(client.clone(), namespace);

    let secret_fut = tokio::time::timeout(HELM_FETCH_TIMEOUT, secret_api.list(&params));
    let cm_fut = tokio::time::timeout(HELM_FETCH_TIMEOUT, cm_api.list(&params));
    let (s_res, c_res) = tokio::join!(secret_fut, cm_fut);

    let mut objects = combine_driver_objects(
        flatten_secret_list_result(s_res),
        flatten_configmap_list_result(c_res),
    )?;
    if objects.is_empty() {
        // Fallback for non-standard Helm storage objects missing the `name` label
        // (whose release name is parsed from `sh.helm.release.v1.<name>.v<rev>`).
        let fallback_params = ListParams::default().labels(HELM_RELEASE_LABEL_SELECTOR);
        let secret_fut = tokio::time::timeout(HELM_FETCH_TIMEOUT, secret_api.list(&fallback_params));
        let cm_fut = tokio::time::timeout(HELM_FETCH_TIMEOUT, cm_api.list(&fallback_params));
        let (s_res, c_res) = tokio::join!(secret_fut, cm_fut);
        objects = combine_driver_objects(
            flatten_secret_list_result(s_res),
            flatten_configmap_list_result(c_res),
        )?;
    }
    detail_from_storage_objects(namespace, name, &objects, revision)
}

/// Groups raw storage objects by `(namespace, release_name)` and decodes only the latest
/// revision's payload for each release. Corrupt secrets are logged and skipped.
pub fn summaries_from_storage_objects(objects: &[RawHelmStorageObject]) -> Vec<HelmReleaseSummary> {
    let mut grouped: BTreeMap<(String, String), Vec<&RawHelmStorageObject>> = BTreeMap::new();
    for obj in objects {
        grouped
            .entry((obj.namespace.clone(), obj.release_name.clone()))
            .or_default()
            .push(obj);
    }

    let mut summaries = Vec::with_capacity(grouped.len());
    for ((namespace, release_name), mut entries) in grouped {
        entries.sort_by_key(|entry| (std::cmp::Reverse(entry.revision), driver_priority(entry.driver)));
        let mut deduped: Vec<&RawHelmStorageObject> = Vec::with_capacity(entries.len());
        for entry in entries {
            if deduped
                .last()
                .is_some_and(|prev| prev.revision == entry.revision)
            {
                continue;
            }
            deduped.push(entry);
        }

        let mut decoded_latest = None;
        let mut skipped_corrupt = 0usize;
        for candidate in &deduped {
            match decode_release_payload(&candidate.payload) {
                Ok(raw) => {
                    decoded_latest = Some((*candidate, raw));
                    break;
                }
                Err(err) => {
                    skipped_corrupt += 1;
                    warn!(
                        namespace = %namespace,
                        release = %release_name,
                        object = %candidate.object_name,
                        error = %err,
                        "Skipping corrupt Helm release storage object"
                    );
                }
            }
        }

        let Some((latest_obj, raw)) = decoded_latest else {
            continue;
        };
        let total_revisions = deduped.len().saturating_sub(skipped_corrupt);

        let updated_at = raw
            .info
            .last_deployed
            .clone()
            .or_else(|| raw.info.first_deployed.clone());
        let updated_age = format_rfc3339_age(updated_at.as_deref());

        summaries.push(HelmReleaseSummary {
            name: if release_name.is_empty() {
                raw.name
            } else {
                release_name
            },
            namespace: if namespace.is_empty() {
                raw.namespace
            } else {
                namespace
            },
            chart_name: raw.chart.metadata.name,
            chart_version: raw.chart.metadata.version,
            app_version: raw.chart.metadata.app_version,
            revision: if raw.version > 0 {
                raw.version
            } else {
                latest_obj.revision
            },
            total_revisions,
            status: raw.info.status,
            updated_at,
            updated_age,
            description: raw.info.description,
            driver: latest_obj.driver,
        });
    }

    summaries.sort_by(|a, b| a.namespace.cmp(&b.namespace).then_with(|| a.name.cmp(&b.name)));
    summaries
}

/// Builds a `HelmReleaseDetail` and sorted revision history from all storage objects belonging
/// to a single release.
pub fn detail_from_storage_objects(
    namespace: &str,
    name: &str,
    objects: &[RawHelmStorageObject],
    requested_revision: Option<i64>,
) -> Result<HelmReleaseDetail, HelmError> {
    let mut matching: Vec<&RawHelmStorageObject> = objects
        .iter()
        .filter(|obj| obj.namespace == namespace && obj.release_name == name)
        .collect();
    if matching.is_empty() {
        return Err(HelmError::NotFound(format!(
            "Helm release '{name}' was not found in namespace '{namespace}'"
        )));
    }

    matching.sort_by_key(|obj| (std::cmp::Reverse(obj.revision), driver_priority(obj.driver)));

    let mut decoded_entries = Vec::with_capacity(matching.len());
    for obj in matching {
        match decode_release_payload(&obj.payload) {
            Ok(raw) => {
                let rev = if raw.version > 0 {
                    raw.version
                } else {
                    obj.revision
                };
                decoded_entries.push((rev, obj.driver, raw));
            }
            Err(err) => {
                warn!(
                    namespace = %namespace,
                    release = %name,
                    object = %obj.object_name,
                    error = %err,
                    "Skipping corrupt Helm release revision object"
                );
            }
        }
    }

    if decoded_entries.is_empty() {
        return Err(HelmError::Decode(format!(
            "No valid Helm revisions could be decoded for '{name}' in '{namespace}'"
        )));
    }

    decoded_entries.sort_by_key(|(rev, driver, _)| (std::cmp::Reverse(*rev), driver_priority(*driver)));
    let mut deduped_entries = Vec::with_capacity(decoded_entries.len());
    for entry in decoded_entries {
        if deduped_entries
            .last()
            .is_some_and(|(prev_rev, _, _): &(i64, HelmStorageDriver, _)| *prev_rev == entry.0)
        {
            continue;
        }
        deduped_entries.push(entry);
    }
    let decoded_entries = deduped_entries;
    let latest_revision = decoded_entries[0].0;

    let revisions: Vec<HelmRevisionInfo> = decoded_entries
        .iter()
        .map(|(rev, driver, raw)| {
            let updated_at = raw
                .info
                .last_deployed
                .clone()
                .or_else(|| raw.info.first_deployed.clone());
            let updated_age = format_rfc3339_age(updated_at.as_deref());
            HelmRevisionInfo {
                revision: *rev,
                status: raw.info.status.clone(),
                chart_name: raw.chart.metadata.name.clone(),
                chart_version: raw.chart.metadata.version.clone(),
                app_version: raw.chart.metadata.app_version.clone(),
                updated_at,
                updated_age,
                description: raw.info.description.clone(),
                driver: *driver,
                is_latest: *rev == latest_revision,
            }
        })
        .collect();

    let target_revision = requested_revision.unwrap_or(latest_revision);
    let Some((selected_rev, selected_driver, selected_raw)) = decoded_entries
        .into_iter()
        .find(|(rev, _, _)| *rev == target_revision)
    else {
        return Err(HelmError::NotFound(format!(
            "Revision #{target_revision} for Helm release '{name}' was not found in namespace '{namespace}'"
        )));
    };

    let updated_at = selected_raw
        .info
        .last_deployed
        .clone()
        .or_else(|| selected_raw.info.first_deployed.clone());
    let updated_age = format_rfc3339_age(updated_at.as_deref());
    let user_values_yaml = format_values_yaml(&selected_raw.config);
    let coalesced = coalesce_values(&selected_raw.chart.values, &selected_raw.config);
    let computed_values_yaml = format_values_yaml(&coalesced);

    Ok(HelmReleaseDetail {
        name: if name.is_empty() {
            selected_raw.name
        } else {
            name.to_string()
        },
        namespace: if namespace.is_empty() {
            selected_raw.namespace
        } else {
            namespace.to_string()
        },
        revision: selected_rev,
        latest_revision,
        status: selected_raw.info.status,
        chart_name: selected_raw.chart.metadata.name,
        chart_version: selected_raw.chart.metadata.version,
        app_version: selected_raw.chart.metadata.app_version,
        first_deployed: selected_raw.info.first_deployed,
        last_deployed: selected_raw.info.last_deployed,
        updated_age,
        description: selected_raw.info.description,
        notes: selected_raw.info.notes,
        driver: selected_driver,
        user_values_yaml,
        computed_values_yaml,
        manifest: selected_raw.manifest,
        revisions,
    })
}

pub(crate) fn combine_driver_objects(
    secrets_res: Result<Vec<RawHelmStorageObject>, HelmError>,
    configmaps_res: Result<Vec<RawHelmStorageObject>, HelmError>,
) -> Result<Vec<RawHelmStorageObject>, HelmError> {
    match (secrets_res, configmaps_res) {
        (Ok(mut secrets), Ok(configmaps)) => {
            secrets.extend(configmaps);
            Ok(secrets)
        }
        (Ok(secrets), Err(HelmError::Forbidden(msg))) => {
            debug!(error = %msg, "Ignoring ConfigMap 403 for Helm releases because Secret driver succeeded");
            Ok(secrets)
        }
        (Ok(secrets), Err(err)) => {
            if secrets.is_empty() {
                Err(err)
            } else {
                warn!(error = %err, "ConfigMap driver query failed for Helm releases; continuing with Secret driver results");
                Ok(secrets)
            }
        }
        (Err(HelmError::Forbidden(msg)), Ok(configmaps)) => {
            if configmaps.is_empty() {
                Err(HelmError::Forbidden(msg))
            } else {
                debug!(error = %msg, "Secret driver returned 403, using ConfigMap Helm releases");
                Ok(configmaps)
            }
        }
        (Err(err @ HelmError::Forbidden(_)), Err(_)) => Err(err),
        (Err(err), Ok(configmaps)) => {
            if configmaps.is_empty() {
                Err(err)
            } else {
                warn!(error = %err, "Secret driver query failed for Helm releases; continuing with ConfigMap driver results");
                Ok(configmaps)
            }
        }
        (Err(err), Err(_)) => Err(err),
    }
}

fn merge_storage_results(
    results: Vec<Result<Vec<RawHelmStorageObject>, HelmError>>,
) -> Result<Vec<RawHelmStorageObject>, HelmError> {
    let mut combined = Vec::new();
    let mut first_forbidden: Option<HelmError> = None;
    let mut first_error: Option<HelmError> = None;
    let mut any_ok = false;

    for res in results {
        match res {
            Ok(items) => {
                any_ok = true;
                combined.extend(items);
            }
            Err(err @ HelmError::Forbidden(_)) => {
                if first_forbidden.is_none() {
                    first_forbidden = Some(err);
                }
            }
            Err(err) => {
                if first_error.is_none() {
                    first_error = Some(err);
                }
            }
        }
    }

    if any_ok {
        if let Some(err) = first_forbidden.or(first_error) {
            warn!(error = %err, "Partial namespace failure while listing Helm releases; returning results from accessible namespaces");
        }
        Ok(combined)
    } else if let Some(err) = first_forbidden {
        Err(err)
    } else if let Some(err) = first_error {
        Err(err)
    } else {
        Ok(combined)
    }
}

fn driver_priority(driver: HelmStorageDriver) -> u8 {
    match driver {
        HelmStorageDriver::Secret => 0,
        HelmStorageDriver::ConfigMap => 1,
    }
}

fn flatten_secret_list_result(
    res: Result<Result<kube::api::ObjectList<Secret>, kube::Error>, tokio::time::error::Elapsed>,
) -> Result<Vec<RawHelmStorageObject>, HelmError> {
    match res {
        Ok(Ok(list)) => Ok(list.items.into_iter().filter_map(secret_to_storage_object).collect()),
        Ok(Err(err)) => Err(classify_helm_error(err)),
        Err(_) => Err(HelmError::Timeout(
            "Timed out listing Helm release Secrets".to_string(),
        )),
    }
}

fn flatten_configmap_list_result(
    res: Result<Result<kube::api::ObjectList<ConfigMap>, kube::Error>, tokio::time::error::Elapsed>,
) -> Result<Vec<RawHelmStorageObject>, HelmError> {
    match res {
        Ok(Ok(list)) => Ok(list
            .items
            .into_iter()
            .filter_map(configmap_to_storage_object)
            .collect()),
        Ok(Err(err)) => Err(classify_helm_error(err)),
        Err(_) => Err(HelmError::Timeout(
            "Timed out listing Helm release ConfigMaps".to_string(),
        )),
    }
}

fn secret_to_storage_object(secret: Secret) -> Option<RawHelmStorageObject> {
    let object_name = secret.metadata.name.clone().unwrap_or_default();
    let namespace = secret
        .metadata
        .namespace
        .clone()
        .unwrap_or_else(|| "default".to_string());
    let labels = secret.metadata.labels.as_ref();
    let (release_name, revision) = extract_release_identity(labels, &object_name)?;
    let payload = secret.data?.remove("release")?.0;

    Some(RawHelmStorageObject {
        object_name,
        namespace,
        release_name,
        revision,
        driver: HelmStorageDriver::Secret,
        payload,
    })
}

fn configmap_to_storage_object(cm: ConfigMap) -> Option<RawHelmStorageObject> {
    let object_name = cm.metadata.name.clone().unwrap_or_default();
    let namespace = cm
        .metadata
        .namespace
        .clone()
        .unwrap_or_else(|| "default".to_string());
    let labels = cm.metadata.labels.as_ref();
    let (release_name, revision) = extract_release_identity(labels, &object_name)?;
    let payload = cm.data?.remove("release")?.into_bytes();

    Some(RawHelmStorageObject {
        object_name,
        namespace,
        release_name,
        revision,
        driver: HelmStorageDriver::ConfigMap,
        payload,
    })
}

fn extract_release_identity(
    labels: Option<&BTreeMap<String, String>>,
    object_name: &str,
) -> Option<(String, i64)> {
    if let Some(labels) = labels {
        if let (Some(name), Some(ver_str)) = (labels.get("name"), labels.get("version")) {
            if !name.is_empty() {
                if let Ok(rev) = ver_str.parse::<i64>() {
                    if rev > 0 {
                        return Some((name.clone(), rev));
                    }
                }
            }
        }
    }
    parse_release_name_and_revision(object_name)
}

fn format_rfc3339_age(timestamp: Option<&str>) -> String {
    let Some(raw) = timestamp.filter(|s| !s.trim().is_empty()) else {
        return "-".to_string();
    };
    let Ok(parsed) = DateTime::parse_from_rfc3339(raw) else {
        return "-".to_string();
    };
    let time = Time(parsed.with_timezone(&Utc));
    format_age(&Some(time))
}
