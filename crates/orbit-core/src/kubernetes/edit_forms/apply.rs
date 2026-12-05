use serde_json::{Map, Value};

use super::*;

pub fn apply_edit_form(raw_data: &Value, form: &EditFormModel) -> Value {
    let mut root = match raw_data.as_object() {
        Some(map) => map.clone(),
        None => Map::new(),
    };

    match form {
        EditFormModel::ConfigMap(cm) => {
            let meta = ensure_object_mut(&mut root, "metadata");
            set_or_remove_map_field(meta, "labels", kv_entries_to_map(&cm.labels));
            set_or_remove_map_field(meta, "annotations", kv_entries_to_map(&cm.annotations));
            set_or_remove_map_field(&mut root, "data", kv_entries_to_map(&cm.data));
        }
        EditFormModel::Secret(secret) => {
            let meta = ensure_object_mut(&mut root, "metadata");
            set_or_remove_map_field(meta, "labels", kv_entries_to_map(&secret.labels));
            set_or_remove_map_field(meta, "annotations", kv_entries_to_map(&secret.annotations));
            root.insert(
                "type".to_string(),
                Value::String(secret.secret_type.clone()),
            );

            let mut encoded_map = Map::new();
            for (k, raw_encoded) in &secret.preserved_binary_data {
                encoded_map.insert(k.clone(), Value::String(raw_encoded.clone()));
            }
            for entry in &secret.data {
                let key = entry.key.trim();
                if !key.is_empty() {
                    encoded_map.insert(
                        key.to_string(),
                        Value::String(encode_secret_value(&entry.value)),
                    );
                }
            }
            set_or_remove_map_field(&mut root, "data", encoded_map);
            root.remove("stringData");
        }
        EditFormModel::Namespace(ns) => {
            let meta = ensure_object_mut(&mut root, "metadata");
            set_or_remove_map_field(meta, "labels", kv_entries_to_map(&ns.labels));
            set_or_remove_map_field(meta, "annotations", kv_entries_to_map(&ns.annotations));

            let clean_finalizers = clean_string_vec(&ns.finalizers);
            if !clean_finalizers.is_empty() {
                let spec = ensure_object_mut(&mut root, "spec");
                spec.insert("finalizers".to_string(), Value::Array(clean_finalizers));
            } else if let Some(Value::Object(spec)) = root.get_mut("spec") {
                spec.remove("finalizers");
                if spec.is_empty() {
                    root.remove("spec");
                }
            }
        }
        EditFormModel::PersistentVolume(pv) => {
            let meta = ensure_object_mut(&mut root, "metadata");
            if !pv.name.trim().is_empty() {
                meta.insert(
                    "name".to_string(),
                    Value::String(pv.name.trim().to_string()),
                );
            }
            meta.remove("namespace");
            set_or_remove_map_field(meta, "labels", kv_entries_to_map(&pv.labels));
            set_or_remove_map_field(meta, "annotations", kv_entries_to_map(&pv.annotations));
            let clean_finalizers = clean_string_vec(&pv.finalizers);
            if clean_finalizers.is_empty() {
                meta.remove("finalizers");
            } else {
                meta.insert("finalizers".to_string(), Value::Array(clean_finalizers));
            }

            let spec = ensure_object_mut(&mut root, "spec");
            let cap = ensure_object_mut(spec, "capacity");
            cap.insert(
                "storage".to_string(),
                Value::String(pv.capacity.trim().to_string()),
            );
            spec.insert(
                "accessModes".to_string(),
                Value::Array(
                    pv.access_modes
                        .iter()
                        .map(|m| Value::String(m.clone()))
                        .collect(),
                ),
            );
            spec.insert(
                "persistentVolumeReclaimPolicy".to_string(),
                Value::String(pv.reclaim_policy.clone()),
            );
            if pv.storage_class_name.trim().is_empty() {
                spec.remove("storageClassName");
            } else {
                spec.insert(
                    "storageClassName".to_string(),
                    Value::String(pv.storage_class_name.trim().to_string()),
                );
            }
            let clean_mount_options = clean_string_vec(&pv.mount_options);
            if clean_mount_options.is_empty() {
                spec.remove("mountOptions");
            } else {
                spec.insert(
                    "mountOptions".to_string(),
                    Value::Array(clean_mount_options),
                );
            }
        }
        EditFormModel::PersistentVolumeClaim(pvc) => {
            let meta = ensure_object_mut(&mut root, "metadata");
            if !pvc.name.trim().is_empty() {
                meta.insert(
                    "name".to_string(),
                    Value::String(pvc.name.trim().to_string()),
                );
            }
            if !pvc.namespace.trim().is_empty() {
                meta.insert(
                    "namespace".to_string(),
                    Value::String(pvc.namespace.trim().to_string()),
                );
            }
            set_or_remove_map_field(meta, "labels", kv_entries_to_map(&pvc.labels));
            set_or_remove_map_field(meta, "annotations", kv_entries_to_map(&pvc.annotations));

            let spec = ensure_object_mut(&mut root, "spec");
            let resources = ensure_object_mut(spec, "resources");
            let requests = ensure_object_mut(resources, "requests");
            requests.insert(
                "storage".to_string(),
                Value::String(pvc.storage_request.trim().to_string()),
            );
        }
        EditFormModel::StorageClass(sc) => {
            let meta = ensure_object_mut(&mut root, "metadata");
            if !sc.name.trim().is_empty() {
                meta.insert(
                    "name".to_string(),
                    Value::String(sc.name.trim().to_string()),
                );
            }
            meta.remove("namespace");
            set_or_remove_map_field(meta, "labels", kv_entries_to_map(&sc.labels));

            let mut annotations = kv_entries_to_map(&sc.annotations);
            if sc.is_default_class {
                annotations.insert(
                    STORAGE_CLASS_DEFAULT_ANNOTATION.to_string(),
                    Value::String("true".to_string()),
                );
            } else {
                annotations.remove(STORAGE_CLASS_DEFAULT_ANNOTATION);
                annotations.remove(STORAGE_CLASS_BETA_DEFAULT_ANNOTATION);
            }
            set_or_remove_map_field(meta, "annotations", annotations);

            root.insert(
                "allowVolumeExpansion".to_string(),
                Value::Bool(sc.allow_volume_expansion),
            );
            let clean_mount_options = clean_string_vec(&sc.mount_options);
            if clean_mount_options.is_empty() {
                root.remove("mountOptions");
            } else {
                root.insert(
                    "mountOptions".to_string(),
                    Value::Array(clean_mount_options),
                );
            }
        }
        EditFormModel::Deployment(dep) => {
            apply_meta_labels_annotations(&mut root, &dep.labels, &dep.annotations);
            let spec = ensure_object_mut(&mut root, "spec");
            set_or_remove_u64_str(spec, "replicas", &dep.replicas);
            set_or_remove_bool(spec, "paused", dep.paused);
            set_or_remove_u64_str(spec, "minReadySeconds", &dep.min_ready_seconds);
            set_or_remove_u64_str(spec, "revisionHistoryLimit", &dep.revision_history_limit);
            set_or_remove_u64_str(
                spec,
                "progressDeadlineSeconds",
                &dep.progress_deadline_seconds,
            );
            let strategy = ensure_object_mut(spec, "strategy");
            let st_type = if dep.strategy_type.trim().is_empty() {
                "RollingUpdate"
            } else {
                dep.strategy_type.trim()
            };
            strategy.insert("type".to_string(), Value::String(st_type.to_string()));
            if st_type == "RollingUpdate" {
                let rolling = ensure_object_mut(strategy, "rollingUpdate");
                set_int_or_str_quantity(rolling, "maxSurge", &dep.max_surge);
                set_int_or_str_quantity(rolling, "maxUnavailable", &dep.max_unavailable);
            } else {
                strategy.remove("rollingUpdate");
            }
            apply_template_fields(spec, &dep.pod_labels, &dep.pod_annotations, &dep.pod_spec);
        }
        EditFormModel::StatefulSet(sts) => {
            apply_meta_labels_annotations(&mut root, &sts.labels, &sts.annotations);
            let spec = ensure_object_mut(&mut root, "spec");
            set_or_remove_u64_str(spec, "replicas", &sts.replicas);
            set_or_remove_trimmed_str(spec, "serviceName", &sts.service_name);
            set_or_remove_trimmed_str(spec, "podManagementPolicy", &sts.pod_management_policy);
            set_or_remove_u64_str(spec, "minReadySeconds", &sts.min_ready_seconds);
            set_or_remove_u64_str(spec, "revisionHistoryLimit", &sts.revision_history_limit);
            let strategy = ensure_object_mut(spec, "updateStrategy");
            let st_type = if sts.strategy_type.trim().is_empty() {
                "RollingUpdate"
            } else {
                sts.strategy_type.trim()
            };
            strategy.insert("type".to_string(), Value::String(st_type.to_string()));
            if st_type == "RollingUpdate" {
                let rolling = ensure_object_mut(strategy, "rollingUpdate");
                set_or_remove_u64_str(rolling, "partition", &sts.partition);
                set_int_or_str_quantity(rolling, "maxUnavailable", &sts.max_unavailable);
            } else {
                strategy.remove("rollingUpdate");
            }
            apply_template_fields(spec, &sts.pod_labels, &sts.pod_annotations, &sts.pod_spec);
        }
        EditFormModel::DaemonSet(ds) => {
            apply_meta_labels_annotations(&mut root, &ds.labels, &ds.annotations);
            let spec = ensure_object_mut(&mut root, "spec");
            set_or_remove_u64_str(spec, "minReadySeconds", &ds.min_ready_seconds);
            set_or_remove_u64_str(spec, "revisionHistoryLimit", &ds.revision_history_limit);
            let strategy = ensure_object_mut(spec, "updateStrategy");
            let st_type = if ds.strategy_type.trim().is_empty() {
                "RollingUpdate"
            } else {
                ds.strategy_type.trim()
            };
            strategy.insert("type".to_string(), Value::String(st_type.to_string()));
            if st_type == "RollingUpdate" {
                let rolling = ensure_object_mut(strategy, "rollingUpdate");
                set_int_or_str_quantity(rolling, "maxUnavailable", &ds.max_unavailable);
                set_int_or_str_quantity(rolling, "maxSurge", &ds.max_surge);
            } else {
                strategy.remove("rollingUpdate");
            }
            apply_template_fields(spec, &ds.pod_labels, &ds.pod_annotations, &ds.pod_spec);
        }
        EditFormModel::ReplicaSet(rs) => {
            apply_meta_labels_annotations(&mut root, &rs.labels, &rs.annotations);
            let spec = ensure_object_mut(&mut root, "spec");
            set_or_remove_u64_str(spec, "replicas", &rs.replicas);
            set_or_remove_u64_str(spec, "minReadySeconds", &rs.min_ready_seconds);
            apply_template_fields(spec, &rs.pod_labels, &rs.pod_annotations, &rs.pod_spec);
        }
        EditFormModel::Job(job) => {
            apply_meta_labels_annotations(&mut root, &job.labels, &job.annotations);
            let spec = ensure_object_mut(&mut root, "spec");
            set_or_remove_u64_str(spec, "completions", &job.completions);
            set_or_remove_u64_str(spec, "parallelism", &job.parallelism);
            set_or_remove_u64_str(spec, "backoffLimit", &job.backoff_limit);
            set_or_remove_u64_str(spec, "activeDeadlineSeconds", &job.active_deadline_seconds);
            set_or_remove_u64_str(
                spec,
                "ttlSecondsAfterFinished",
                &job.ttl_seconds_after_finished,
            );
            set_or_remove_bool(spec, "suspend", job.suspend);
            set_or_remove_trimmed_str(spec, "completionMode", &job.completion_mode);
            set_or_remove_u64_str(spec, "backoffLimitPerIndex", &job.backoff_limit_per_index);
            set_or_remove_u64_str(spec, "maxFailedIndexes", &job.max_failed_indexes);
            set_or_remove_trimmed_str(spec, "podReplacementPolicy", &job.pod_replacement_policy);
            apply_template_fields(spec, &job.pod_labels, &job.pod_annotations, &job.pod_spec);
        }
        EditFormModel::CronJob(cj) => {
            apply_meta_labels_annotations(&mut root, &cj.labels, &cj.annotations);
            let spec = ensure_object_mut(&mut root, "spec");
            set_or_remove_trimmed_str(spec, "schedule", &cj.schedule);
            set_or_remove_trimmed_str(spec, "concurrencyPolicy", &cj.concurrency_policy);
            set_or_remove_bool(spec, "suspend", cj.suspend);
            set_or_remove_u64_str(
                spec,
                "startingDeadlineSeconds",
                &cj.starting_deadline_seconds,
            );
            set_or_remove_u64_str(
                spec,
                "successfulJobsHistoryLimit",
                &cj.successful_jobs_history_limit,
            );
            set_or_remove_u64_str(
                spec,
                "failedJobsHistoryLimit",
                &cj.failed_jobs_history_limit,
            );
            let job_tpl = ensure_object_mut(spec, "jobTemplate");
            let job_spec = ensure_object_mut(job_tpl, "spec");
            set_or_remove_u64_str(job_spec, "completions", &cj.completions);
            set_or_remove_u64_str(job_spec, "parallelism", &cj.parallelism);
            set_or_remove_u64_str(job_spec, "backoffLimit", &cj.backoff_limit);
            set_or_remove_u64_str(
                job_spec,
                "activeDeadlineSeconds",
                &cj.active_deadline_seconds,
            );
            set_or_remove_u64_str(
                job_spec,
                "ttlSecondsAfterFinished",
                &cj.ttl_seconds_after_finished,
            );
            apply_template_fields(job_spec, &cj.pod_labels, &cj.pod_annotations, &cj.pod_spec);
        }
        EditFormModel::Pod(pod) => {
            apply_meta_labels_annotations(&mut root, &pod.labels, &pod.annotations);
            let spec = ensure_object_mut(&mut root, "spec");
            apply_pod_spec_form(spec, &pod.pod_spec);
        }
        EditFormModel::Service(svc) => network::apply_service_form(&mut root, svc),
        EditFormModel::Ingress(ing) => network::apply_ingress_form(&mut root, ing),
        EditFormModel::Node(n) => node::apply_node_form(&mut root, n),
        EditFormModel::HorizontalPodAutoscaler(h) => hpa::apply_hpa_form(&mut root, h),
        EditFormModel::NetworkPolicy(np) => {
            network_policy::apply_network_policy_form(&mut root, np)
        }
        EditFormModel::ResourceQuota(rq) => quota::apply_resource_quota_form(&mut root, rq),
        EditFormModel::LimitRange(lr) => quota::apply_limit_range_form(&mut root, lr),
        EditFormModel::AdmissionWebhook(wh) => {
            admission_webhook::apply_admission_webhook_form(&mut root, wh)
        }
        EditFormModel::MetadataFallback(fallback) => {
            let meta = ensure_object_mut(&mut root, "metadata");
            if !fallback.name.trim().is_empty() {
                meta.insert(
                    "name".to_string(),
                    Value::String(fallback.name.trim().to_string()),
                );
            }
            match fallback
                .namespace
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(ns) => {
                    meta.insert("namespace".to_string(), Value::String(ns.to_string()));
                }
                None => {
                    meta.remove("namespace");
                }
            }
            set_or_remove_map_field(meta, "labels", kv_entries_to_map(&fallback.labels));
            set_or_remove_map_field(
                meta,
                "annotations",
                kv_entries_to_map(&fallback.annotations),
            );
        }
    }

    Value::Object(root)
}
