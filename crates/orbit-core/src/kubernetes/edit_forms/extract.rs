use serde_json::Value;

use super::*;

pub fn extract_edit_form(kind: &str, raw_data: &Value) -> EditFormModel {
    let meta = raw_data.get("metadata").and_then(Value::as_object);
    let spec = raw_data.get("spec").and_then(Value::as_object);

    match kind {
        "ConfigMap" => EditFormModel::ConfigMap(ConfigMapFormValues {
            data: map_to_kv_entries(raw_data.get("data")),
            labels: map_to_kv_entries(meta.and_then(|m| m.get("labels"))),
            annotations: map_to_kv_entries(meta.and_then(|m| m.get("annotations"))),
        }),
        "Secret" => {
            let secret_type = raw_data
                .get("type")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or("Opaque")
                .to_string();

            let mut data = Vec::new();
            let mut preserved_binary_data = std::collections::BTreeMap::new();
            if let Some(encoded_map) = raw_data.get("data").and_then(Value::as_object) {
                for (k, v) in encoded_map {
                    let raw_encoded = value_as_string(v);
                    if let Some(decoded) = decode_secret_utf8(&raw_encoded) {
                        data.push(KeyValueEntry {
                            key: k.clone(),
                            value: decoded,
                        });
                    } else {
                        preserved_binary_data.insert(k.clone(), raw_encoded);
                    }
                }
            }
            if let Some(string_data) = raw_data.get("stringData").and_then(Value::as_object) {
                for (k, v) in string_data {
                    let plain = value_as_string(v);
                    preserved_binary_data.remove(k);
                    if let Some(existing) = data.iter_mut().find(|entry| entry.key == *k) {
                        existing.value = plain;
                    } else {
                        data.push(KeyValueEntry {
                            key: k.clone(),
                            value: plain,
                        });
                    }
                }
            }

            EditFormModel::Secret(SecretFormValues {
                secret_type,
                data,
                preserved_binary_data,
                labels: map_to_kv_entries(meta.and_then(|m| m.get("labels"))),
                annotations: map_to_kv_entries(meta.and_then(|m| m.get("annotations"))),
            })
        }
        "Namespace" => {
            let name = meta
                .and_then(|m| m.get("name"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let status_phase = raw_data
                .get("status")
                .and_then(|s| s.get("phase"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or("Active")
                .to_string();
            EditFormModel::Namespace(NamespaceFormValues {
                name,
                status_phase,
                finalizers: value_to_string_vec(spec.and_then(|s| s.get("finalizers"))),
                labels: map_to_kv_entries(meta.and_then(|m| m.get("labels"))),
                annotations: map_to_kv_entries(meta.and_then(|m| m.get("annotations"))),
            })
        }
        "PersistentVolume" => {
            let mut access_modes = value_to_string_vec(spec.and_then(|s| s.get("accessModes")));
            if access_modes.is_empty() {
                access_modes.push("ReadWriteOnce".to_string());
            }
            let capacity = spec
                .and_then(|s| s.get("capacity"))
                .and_then(|c| c.get("storage"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or("10Gi")
                .to_string();
            EditFormModel::PersistentVolume(PvFormValues {
                name: meta
                    .and_then(|m| m.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                capacity,
                access_modes,
                reclaim_policy: spec
                    .and_then(|s| s.get("persistentVolumeReclaimPolicy"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Retain")
                    .to_string(),
                storage_class_name: spec
                    .and_then(|s| s.get("storageClassName"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                volume_mode: spec
                    .and_then(|s| s.get("volumeMode"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Filesystem")
                    .to_string(),
                mount_options: value_to_string_vec(spec.and_then(|s| s.get("mountOptions"))),
                finalizers: value_to_string_vec(meta.and_then(|m| m.get("finalizers"))),
                labels: map_to_kv_entries(meta.and_then(|m| m.get("labels"))),
                annotations: map_to_kv_entries(meta.and_then(|m| m.get("annotations"))),
                source_summary: extract_pv_source_summary(spec),
                claim_ref_summary: extract_pv_claim_ref_summary(spec),
            })
        }
        "PersistentVolumeClaim" => {
            let mut access_modes = value_to_string_vec(spec.and_then(|s| s.get("accessModes")));
            if access_modes.is_empty() {
                access_modes.push("ReadWriteOnce".to_string());
            }
            let storage_request = spec
                .and_then(|s| s.get("resources"))
                .and_then(|r| r.get("requests"))
                .and_then(|req| req.get("storage"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or("10Gi")
                .to_string();
            EditFormModel::PersistentVolumeClaim(PvcFormValues {
                name: meta
                    .and_then(|m| m.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                namespace: meta
                    .and_then(|m| m.get("namespace"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("default")
                    .to_string(),
                initial_storage_request: storage_request.clone(),
                storage_request,
                access_modes,
                storage_class_name: spec
                    .and_then(|s| s.get("storageClassName"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                volume_name: spec
                    .and_then(|s| s.get("volumeName"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                volume_mode: spec
                    .and_then(|s| s.get("volumeMode"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Filesystem")
                    .to_string(),
                labels: map_to_kv_entries(meta.and_then(|m| m.get("labels"))),
                annotations: map_to_kv_entries(meta.and_then(|m| m.get("annotations"))),
            })
        }
        "StorageClass" => {
            let annotations_map = meta
                .and_then(|m| m.get("annotations"))
                .and_then(Value::as_object);
            let is_default_class = annotations_map
                .and_then(|a| a.get(STORAGE_CLASS_DEFAULT_ANNOTATION))
                .and_then(Value::as_str)
                == Some("true")
                || annotations_map
                    .and_then(|a| a.get(STORAGE_CLASS_BETA_DEFAULT_ANNOTATION))
                    .and_then(Value::as_str)
                    == Some("true");
            let annotations = map_to_kv_entries(meta.and_then(|m| m.get("annotations")))
                .into_iter()
                .filter(|entry| {
                    entry.key != STORAGE_CLASS_DEFAULT_ANNOTATION
                        && entry.key != STORAGE_CLASS_BETA_DEFAULT_ANNOTATION
                })
                .collect();

            EditFormModel::StorageClass(StorageClassFormValues {
                name: meta
                    .and_then(|m| m.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                provisioner: raw_data
                    .get("provisioner")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                reclaim_policy: raw_data
                    .get("reclaimPolicy")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Delete")
                    .to_string(),
                volume_binding_mode: raw_data
                    .get("volumeBindingMode")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Immediate")
                    .to_string(),
                is_default_class,
                allow_volume_expansion: raw_data
                    .get("allowVolumeExpansion")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                mount_options: value_to_string_vec(raw_data.get("mountOptions")),
                parameters: map_to_kv_entries(raw_data.get("parameters")),
                labels: map_to_kv_entries(meta.and_then(|m| m.get("labels"))),
                annotations,
            })
        }
        "Deployment" => {
            let strategy = spec
                .and_then(|s| s.get("strategy"))
                .and_then(Value::as_object);
            let rolling = strategy
                .and_then(|st| st.get("rollingUpdate"))
                .and_then(Value::as_object);
            let (pod_labels, pod_annotations, pod_spec) = extract_template_fields(spec, "Always");
            EditFormModel::Deployment(DeploymentFormValues {
                replicas: int_or_default_str(spec, "replicas", "1"),
                paused: spec
                    .and_then(|s| s.get("paused"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                strategy_type: str_or_default(strategy, "type", "RollingUpdate"),
                max_surge: int_or_str_quantity(rolling, "maxSurge", "25%"),
                max_unavailable: int_or_str_quantity(rolling, "maxUnavailable", "25%"),
                min_ready_seconds: int_or_default_str(spec, "minReadySeconds", "0"),
                revision_history_limit: int_or_default_str(spec, "revisionHistoryLimit", "10"),
                progress_deadline_seconds: int_or_default_str(
                    spec,
                    "progressDeadlineSeconds",
                    "600",
                ),
                selector_labels: map_to_kv_entries(
                    spec.and_then(|s| s.get("selector"))
                        .and_then(|sel| sel.get("matchLabels")),
                ),
                labels: map_to_kv_entries(meta.and_then(|m| m.get("labels"))),
                annotations: map_to_kv_entries(meta.and_then(|m| m.get("annotations"))),
                pod_labels,
                pod_annotations,
                pod_spec,
            })
        }
        "StatefulSet" => {
            let strategy = spec
                .and_then(|s| s.get("updateStrategy"))
                .and_then(Value::as_object);
            let rolling = strategy
                .and_then(|st| st.get("rollingUpdate"))
                .and_then(Value::as_object);
            let retention = spec
                .and_then(|s| s.get("persistentVolumeClaimRetentionPolicy"))
                .and_then(Value::as_object);
            let (pod_labels, pod_annotations, pod_spec) = extract_template_fields(spec, "Always");
            EditFormModel::StatefulSet(StatefulSetFormValues {
                replicas: int_or_default_str(spec, "replicas", "1"),
                service_name: non_empty_str(spec, "serviceName"),
                pod_management_policy: str_or_default(spec, "podManagementPolicy", "OrderedReady"),
                strategy_type: str_or_default(strategy, "type", "RollingUpdate"),
                partition: int_or_default_str(rolling, "partition", "0"),
                max_unavailable: int_or_str_quantity(rolling, "maxUnavailable", "1"),
                min_ready_seconds: int_or_default_str(spec, "minReadySeconds", "0"),
                revision_history_limit: int_or_default_str(spec, "revisionHistoryLimit", "10"),
                selector_labels: map_to_kv_entries(
                    spec.and_then(|s| s.get("selector"))
                        .and_then(|sel| sel.get("matchLabels")),
                ),
                labels: map_to_kv_entries(meta.and_then(|m| m.get("labels"))),
                annotations: map_to_kv_entries(meta.and_then(|m| m.get("annotations"))),
                pod_labels,
                pod_annotations,
                pod_spec,
                volume_claim_summaries: extract_volume_claim_summaries(spec),
                pvc_retention_when_deleted: non_empty_str(retention, "whenDeleted"),
                pvc_retention_when_scaled: non_empty_str(retention, "whenScaled"),
            })
        }
        "DaemonSet" => {
            let strategy = spec
                .and_then(|s| s.get("updateStrategy"))
                .and_then(Value::as_object);
            let rolling = strategy
                .and_then(|st| st.get("rollingUpdate"))
                .and_then(Value::as_object);
            let (pod_labels, pod_annotations, pod_spec) = extract_template_fields(spec, "Always");
            EditFormModel::DaemonSet(DaemonSetFormValues {
                strategy_type: str_or_default(strategy, "type", "RollingUpdate"),
                max_unavailable: int_or_str_quantity(rolling, "maxUnavailable", "1"),
                max_surge: int_or_str_quantity(rolling, "maxSurge", "0"),
                min_ready_seconds: int_or_default_str(spec, "minReadySeconds", "0"),
                revision_history_limit: int_or_default_str(spec, "revisionHistoryLimit", "10"),
                selector_labels: map_to_kv_entries(
                    spec.and_then(|s| s.get("selector"))
                        .and_then(|sel| sel.get("matchLabels")),
                ),
                labels: map_to_kv_entries(meta.and_then(|m| m.get("labels"))),
                annotations: map_to_kv_entries(meta.and_then(|m| m.get("annotations"))),
                pod_labels,
                pod_annotations,
                pod_spec,
            })
        }
        "ReplicaSet" => {
            let (pod_labels, pod_annotations, pod_spec) = extract_template_fields(spec, "Always");
            EditFormModel::ReplicaSet(ReplicaSetFormValues {
                replicas: int_or_default_str(spec, "replicas", "1"),
                min_ready_seconds: int_or_default_str(spec, "minReadySeconds", "0"),
                selector_labels: map_to_kv_entries(
                    spec.and_then(|s| s.get("selector"))
                        .and_then(|sel| sel.get("matchLabels")),
                ),
                labels: map_to_kv_entries(meta.and_then(|m| m.get("labels"))),
                annotations: map_to_kv_entries(meta.and_then(|m| m.get("annotations"))),
                pod_labels,
                pod_annotations,
                pod_spec,
            })
        }
        "Job" => {
            let (pod_labels, pod_annotations, pod_spec) = extract_template_fields(spec, "Never");
            EditFormModel::Job(JobFormValues {
                completions: int_or_empty_str(spec, "completions"),
                parallelism: int_or_default_str(spec, "parallelism", "1"),
                backoff_limit: int_or_default_str(spec, "backoffLimit", "6"),
                active_deadline_seconds: int_or_empty_str(spec, "activeDeadlineSeconds"),
                ttl_seconds_after_finished: int_or_empty_str(spec, "ttlSecondsAfterFinished"),
                suspend: spec
                    .and_then(|s| s.get("suspend"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                completion_mode: str_or_default(spec, "completionMode", "NonIndexed"),
                backoff_limit_per_index: int_or_empty_str(spec, "backoffLimitPerIndex"),
                max_failed_indexes: int_or_empty_str(spec, "maxFailedIndexes"),
                pod_replacement_policy: non_empty_str(spec, "podReplacementPolicy"),
                selector_labels: map_to_kv_entries(
                    spec.and_then(|s| s.get("selector"))
                        .and_then(|sel| sel.get("matchLabels")),
                ),
                labels: map_to_kv_entries(meta.and_then(|m| m.get("labels"))),
                annotations: map_to_kv_entries(meta.and_then(|m| m.get("annotations"))),
                pod_labels,
                pod_annotations,
                pod_spec,
            })
        }
        "CronJob" => {
            let job_spec = spec
                .and_then(|s| s.get("jobTemplate"))
                .and_then(|jt| jt.get("spec"))
                .and_then(Value::as_object);
            let (pod_labels, pod_annotations, pod_spec) =
                extract_template_fields(job_spec, "OnFailure");
            EditFormModel::CronJob(CronJobFormValues {
                schedule: str_or_default(spec, "schedule", "*/5 * * * *"),
                concurrency_policy: str_or_default(spec, "concurrencyPolicy", "Allow"),
                suspend: spec
                    .and_then(|s| s.get("suspend"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                starting_deadline_seconds: int_or_empty_str(spec, "startingDeadlineSeconds"),
                successful_jobs_history_limit: int_or_default_str(
                    spec,
                    "successfulJobsHistoryLimit",
                    "3",
                ),
                failed_jobs_history_limit: int_or_default_str(spec, "failedJobsHistoryLimit", "1"),
                completions: int_or_empty_str(job_spec, "completions"),
                parallelism: int_or_default_str(job_spec, "parallelism", "1"),
                backoff_limit: int_or_default_str(job_spec, "backoffLimit", "6"),
                active_deadline_seconds: int_or_empty_str(job_spec, "activeDeadlineSeconds"),
                ttl_seconds_after_finished: int_or_empty_str(job_spec, "ttlSecondsAfterFinished"),
                labels: map_to_kv_entries(meta.and_then(|m| m.get("labels"))),
                annotations: map_to_kv_entries(meta.and_then(|m| m.get("annotations"))),
                pod_labels,
                pod_annotations,
                pod_spec,
            })
        }
        "Pod" => EditFormModel::Pod(PodFormValues {
            labels: map_to_kv_entries(meta.and_then(|m| m.get("labels"))),
            annotations: map_to_kv_entries(meta.and_then(|m| m.get("annotations"))),
            pod_spec: extract_pod_spec_form(spec, "Always"),
        }),
        "Service" => EditFormModel::Service(network::extract_service_form(meta, spec)),
        "Ingress" => EditFormModel::Ingress(network::extract_ingress_form(meta, spec)),
        "Node" => EditFormModel::Node(node::extract_node_form(meta, spec)),
        "HorizontalPodAutoscaler" => {
            EditFormModel::HorizontalPodAutoscaler(hpa::extract_hpa_form(raw_data, meta, spec))
        }
        "NetworkPolicy" => {
            EditFormModel::NetworkPolicy(network_policy::extract_network_policy_form(meta, spec))
        }
        "ResourceQuota" => {
            EditFormModel::ResourceQuota(quota::extract_resource_quota_form(meta, spec))
        }
        "LimitRange" => EditFormModel::LimitRange(quota::extract_limit_range_form(meta, spec)),
        "MutatingWebhookConfiguration" | "ValidatingWebhookConfiguration" => {
            EditFormModel::AdmissionWebhook(admission_webhook::extract_admission_webhook_form(
                kind, raw_data, meta,
            ))
        }
        _ => EditFormModel::MetadataFallback(MetadataFallbackFormValues {
            name: meta
                .and_then(|m| m.get("name"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            namespace: meta
                .and_then(|m| m.get("namespace"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned),
            labels: map_to_kv_entries(meta.and_then(|m| m.get("labels"))),
            annotations: map_to_kv_entries(meta.and_then(|m| m.get("annotations"))),
        }),
    }
}
