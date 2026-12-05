
use super::*;

pub fn validate_edit_form(form: &EditFormModel) -> Option<String> {
    match form {
        EditFormModel::Secret(secret) => {
            if secret.secret_type.trim().is_empty() {
                Some("Secret type is required.".to_string())
            } else {
                None
            }
        }
        EditFormModel::PersistentVolume(pv) => {
            if !is_valid_storage_quantity(&pv.capacity) {
                Some("Capacity must be a valid positive Kubernetes storage quantity (e.g. 10Gi, 500Mi).".to_string())
            } else if pv.access_modes.is_empty() {
                Some("At least one access mode must be selected.".to_string())
            } else {
                None
            }
        }
        EditFormModel::PersistentVolumeClaim(pvc) => {
            if !is_valid_storage_quantity(&pvc.storage_request) {
                Some("Storage request must be a valid positive Kubernetes storage quantity (e.g. 10Gi, 500Mi).".to_string())
            } else if !validate_pvc_storage_expansion(
                &pvc.initial_storage_request,
                &pvc.storage_request,
            ) {
                Some(format!(
                    "PVC storage capacity cannot be shrunk below {}.",
                    pvc.initial_storage_request
                ))
            } else {
                None
            }
        }
        EditFormModel::Deployment(dep) => validate_non_negative_int_str(&dep.replicas, "Replicas")
            .or_else(|| validate_non_negative_int_str(&dep.min_ready_seconds, "Min ready seconds"))
            .or_else(|| {
                validate_non_negative_int_str(&dep.revision_history_limit, "Revision history limit")
            })
            .or_else(|| {
                validate_non_negative_int_str(
                    &dep.progress_deadline_seconds,
                    "Progress deadline seconds",
                )
            })
            .or_else(|| {
                if dep.strategy_type == "RollingUpdate" && !is_valid_max_surge(&dep.max_surge) {
                    Some(
                        "Max surge must be a non-negative integer or percentage (0-100%)."
                            .to_string(),
                    )
                } else if dep.strategy_type == "RollingUpdate"
                    && !is_valid_max_unavailable(&dep.max_unavailable)
                {
                    Some(
                        "Max unavailable must be a non-negative integer or percentage (0-100%)."
                            .to_string(),
                    )
                } else {
                    validate_pod_spec_form(&dep.pod_spec)
                }
            }),
        EditFormModel::StatefulSet(sts) => {
            if sts.service_name.trim().is_empty() || !is_valid_k8s_name(&sts.service_name) {
                return Some("Service name must be a valid Kubernetes RFC 1123 name.".to_string());
            }
            validate_non_negative_int_str(&sts.replicas, "Replicas")
                .or_else(|| validate_non_negative_int_str(&sts.partition, "Partition"))
                .or_else(|| {
                    validate_non_negative_int_str(&sts.min_ready_seconds, "Min ready seconds")
                })
                .or_else(|| {
                    validate_non_negative_int_str(
                        &sts.revision_history_limit,
                        "Revision history limit",
                    )
                })
                .or_else(|| {
                    if sts.strategy_type == "RollingUpdate"
                        && !is_valid_max_unavailable(&sts.max_unavailable)
                    {
                        Some("Max unavailable must be a non-negative integer or percentage (0-100%).".to_string())
                    } else {
                        validate_pod_spec_form(&sts.pod_spec)
                    }
                })
        }
        EditFormModel::DaemonSet(ds) => {
            validate_non_negative_int_str(&ds.min_ready_seconds, "Min ready seconds")
                .or_else(|| {
                    validate_non_negative_int_str(
                        &ds.revision_history_limit,
                        "Revision history limit",
                    )
                })
                .or_else(|| {
                    if ds.strategy_type == "RollingUpdate"
                        && !is_valid_max_unavailable(&ds.max_unavailable)
                    {
                        Some(
                    "Max unavailable must be a non-negative integer or percentage (0-100%)."
                        .to_string(),
                )
                    } else if ds.strategy_type == "RollingUpdate"
                        && !is_valid_max_surge(&ds.max_surge)
                    {
                        Some(
                            "Max surge must be a non-negative integer or percentage (0-100%)."
                                .to_string(),
                        )
                    } else {
                        validate_pod_spec_form(&ds.pod_spec)
                    }
                })
        }
        EditFormModel::ReplicaSet(rs) => validate_non_negative_int_str(&rs.replicas, "Replicas")
            .or_else(|| validate_non_negative_int_str(&rs.min_ready_seconds, "Min ready seconds"))
            .or_else(|| validate_pod_spec_form(&rs.pod_spec)),
        EditFormModel::Job(job) => {
            if job.completion_mode == "Indexed" {
                let valid = job.completions.trim().parse::<u64>().is_ok_and(|n| n >= 1);
                if !valid {
                    return Some("Indexed Jobs require completions >= 1.".to_string());
                }
            }
            validate_non_negative_int_str(&job.completions, "Completions")
                .or_else(|| validate_non_negative_int_str(&job.parallelism, "Parallelism"))
                .or_else(|| validate_non_negative_int_str(&job.backoff_limit, "Backoff limit"))
                .or_else(|| {
                    validate_non_negative_int_str(
                        &job.active_deadline_seconds,
                        "Active deadline seconds",
                    )
                })
                .or_else(|| {
                    validate_non_negative_int_str(
                        &job.ttl_seconds_after_finished,
                        "TTL seconds after finished",
                    )
                })
                .or_else(|| {
                    validate_non_negative_int_str(
                        &job.backoff_limit_per_index,
                        "Backoff limit per index",
                    )
                })
                .or_else(|| {
                    validate_non_negative_int_str(&job.max_failed_indexes, "Max failed indexes")
                })
                .or_else(|| validate_pod_spec_form(&job.pod_spec))
        }
        EditFormModel::CronJob(cj) => {
            if !is_valid_cron(&cj.schedule) {
                return Some("Schedule must be a valid 5-field cron expression or macro (e.g. '*/5 * * * *', '@daily').".to_string());
            }
            validate_non_negative_int_str(
                &cj.starting_deadline_seconds,
                "Starting deadline seconds",
            )
            .or_else(|| {
                validate_non_negative_int_str(
                    &cj.successful_jobs_history_limit,
                    "Successful jobs history limit",
                )
            })
            .or_else(|| {
                validate_non_negative_int_str(
                    &cj.failed_jobs_history_limit,
                    "Failed jobs history limit",
                )
            })
            .or_else(|| validate_non_negative_int_str(&cj.completions, "Completions"))
            .or_else(|| validate_non_negative_int_str(&cj.parallelism, "Parallelism"))
            .or_else(|| validate_non_negative_int_str(&cj.backoff_limit, "Backoff limit"))
            .or_else(|| {
                validate_non_negative_int_str(
                    &cj.active_deadline_seconds,
                    "Active deadline seconds",
                )
            })
            .or_else(|| {
                validate_non_negative_int_str(
                    &cj.ttl_seconds_after_finished,
                    "TTL seconds after finished",
                )
            })
            .or_else(|| validate_pod_spec_form(&cj.pod_spec))
        }
        EditFormModel::Pod(pod) => validate_pod_spec_form(&pod.pod_spec),
        EditFormModel::Service(svc) => network::validate_service_form(svc),
        EditFormModel::Ingress(ing) => network::validate_ingress_form(ing),
        EditFormModel::Node(n) => node::validate_node_form(n),
        EditFormModel::HorizontalPodAutoscaler(h) => hpa::validate_hpa_form(h),
        EditFormModel::NetworkPolicy(np) => network_policy::validate_network_policy_form(np),
        EditFormModel::ResourceQuota(rq) => quota::validate_resource_quota_form(rq),
        EditFormModel::LimitRange(lr) => quota::validate_limit_range_form(lr),
        EditFormModel::AdmissionWebhook(wh) => {
            admission_webhook::validate_admission_webhook_form(wh)
        }
        EditFormModel::ConfigMap(_)
        | EditFormModel::Namespace(_)
        | EditFormModel::StorageClass(_)
        | EditFormModel::MetadataFallback(_) => None,
    }
}
