use std::collections::HashMap;
use std::time::Duration;

use k8s_openapi::api::apps::v1::{DaemonSet, Deployment, ReplicaSet, StatefulSet};
use k8s_openapi::api::core::v1::Pod;
use kube::{
    Client,
    api::{
        Api, ApiResource, DeleteParams, DynamicObject, GroupVersionKind, ListParams, Patch,
        PatchParams,
    },
};

use crate::kubernetes::models;
use crate::kubernetes::namespaces::format_age;

pub const DEPLOYMENT_FETCH_TIMEOUT: Duration = Duration::from_secs(10);
pub const POD_FETCH_TIMEOUT: Duration = Duration::from_secs(10);
pub const STATEFULSET_FETCH_TIMEOUT: Duration = Duration::from_secs(10);
pub const DAEMONSET_FETCH_TIMEOUT: Duration = Duration::from_secs(10);
pub const REPLICASET_FETCH_TIMEOUT: Duration = Duration::from_secs(10);
pub const WORKLOAD_MUTATION_TIMEOUT: Duration = Duration::from_secs(15);

fn bad_request_error(message: impl Into<String>) -> kube::Error {
    kube::Error::Api(kube::error::ErrorResponse {
        status: "Failure".to_string(),
        message: message.into(),
        reason: "BadRequest".to_string(),
        code: 400,
    })
}

pub(crate) fn format_mutation_result<T>(
    res: Result<Result<T, kube::Error>, tokio::time::error::Elapsed>,
    timeout_msg: &str,
) -> Result<T, String> {
    match res {
        Ok(Ok(val)) => Ok(val),
        Ok(Err(kube::Error::Api(api_err))) => Err(api_err.message),
        Ok(Err(err)) => Err(err.to_string()),
        Err(_) => Err(timeout_msg.to_string()),
    }
}

pub fn build_scale_patch(replicas: i32) -> serde_json::Value {
    serde_json::json!({
        "spec": {
            "replicas": replicas
        }
    })
}

pub fn build_restart_patch(timestamp_rfc3339: &str) -> serde_json::Value {
    serde_json::json!({
        "spec": {
            "template": {
                "metadata": {
                    "annotations": {
                        "kubectl.kubernetes.io/restartedAt": timestamp_rfc3339
                    }
                }
            }
        }
    })
}

pub fn build_update_images_patch(containers: &[models::ContainerImageInfo]) -> serde_json::Value {
    let containers_patch: Vec<serde_json::Value> = containers
        .iter()
        .map(|c| {
            serde_json::json!({
                "name": c.name,
                "image": c.image
            })
        })
        .collect();

    serde_json::json!({
        "spec": {
            "template": {
                "spec": {
                    "containers": containers_patch
                }
            }
        }
    })
}

pub fn validate_update_images_input(
    kind: &str,
    containers: &[models::ContainerImageInfo],
) -> Result<(), kube::Error> {
    if !matches!(
        kind,
        "Deployment" | "StatefulSet" | "DaemonSet" | "ReplicaSet"
    ) {
        return Err(bad_request_error(format!(
            "Unsupported update images resource kind: {}",
            kind
        )));
    }
    if containers.is_empty() {
        return Err(bad_request_error("At least one container image is required"));
    }
    for container in containers {
        if container.name.trim().is_empty() {
            return Err(bad_request_error("Container name cannot be empty"));
        }
        let trimmed_image = container.image.trim();
        if trimmed_image.is_empty() || trimmed_image.chars().any(char::is_whitespace) {
            return Err(bad_request_error(format!(
                "Invalid container image for '{}': image cannot be empty or contain whitespace",
                container.name
            )));
        }
    }
    Ok(())
}

pub fn validate_scale_input(kind: &str, replicas: i32) -> Result<(), kube::Error> {
    if replicas < 0 {
        return Err(bad_request_error(format!(
            "Replicas cannot be negative: {}",
            replicas
        )));
    }
    if !matches!(kind, "Deployment" | "StatefulSet" | "ReplicaSet") {
        return Err(bad_request_error(format!(
            "Unsupported scale resource kind: {}",
            kind
        )));
    }
    Ok(())
}

pub async fn scale_resource(
    client: &Client,
    namespace: &str,
    kind: &str,
    name: &str,
    replicas: i32,
) -> Result<(), kube::Error> {
    validate_scale_input(kind, replicas)?;
    tracing::info!(
        kind = %kind,
        namespace = %namespace,
        name = %name,
        replicas = replicas,
        "Sending request to Kubernetes: scale resource"
    );
    let patch = build_scale_patch(replicas);
    let patch_params = PatchParams::default();

    match kind {
        "Deployment" => {
            let api: Api<Deployment> = Api::namespaced(client.clone(), namespace);
            api.patch(name, &patch_params, &Patch::Merge(&patch))
                .await?;
        }
        "StatefulSet" => {
            let api: Api<StatefulSet> = Api::namespaced(client.clone(), namespace);
            api.patch(name, &patch_params, &Patch::Merge(&patch))
                .await?;
        }
        "ReplicaSet" => {
            let api: Api<ReplicaSet> = Api::namespaced(client.clone(), namespace);
            api.patch(name, &patch_params, &Patch::Merge(&patch))
                .await?;
        }
        _ => {
            return Err(bad_request_error(format!(
                "Unsupported scale resource kind: {}",
                kind
            )));
        }
    }
    tracing::info!(
        kind = %kind,
        namespace = %namespace,
        name = %name,
        "Kubernetes request completed: scale resource"
    );
    Ok(())
}

pub async fn redeploy_resource(
    client: &Client,
    namespace: &str,
    kind: &str,
    name: &str,
) -> Result<(), kube::Error> {
    tracing::info!(
        kind = %kind,
        namespace = %namespace,
        name = %name,
        "Sending request to Kubernetes: redeploy/restart resource"
    );
    let now = chrono::Utc::now().to_rfc3339();
    let patch = build_restart_patch(&now);
    let patch_params = PatchParams::default();

    match kind {
        "Deployment" => {
            let api: Api<Deployment> = Api::namespaced(client.clone(), namespace);
            api.patch(name, &patch_params, &Patch::Merge(&patch))
                .await?;
        }
        "StatefulSet" => {
            let api: Api<StatefulSet> = Api::namespaced(client.clone(), namespace);
            api.patch(name, &patch_params, &Patch::Merge(&patch))
                .await?;
        }
        "DaemonSet" => {
            let api: Api<DaemonSet> = Api::namespaced(client.clone(), namespace);
            api.patch(name, &patch_params, &Patch::Merge(&patch))
                .await?;
        }
        _ => {
            return Err(bad_request_error(format!(
                "Unsupported redeploy resource kind: {}",
                kind
            )));
        }
    }
    tracing::info!(
        kind = %kind,
        namespace = %namespace,
        name = %name,
        "Kubernetes request completed: redeploy resource"
    );
    Ok(())
}

pub async fn delete_pod(client: &Client, namespace: &str, name: &str) -> Result<(), kube::Error> {
    tracing::info!(namespace = %namespace, name = %name, "Sending request to Kubernetes: delete pod");
    let api: Api<Pod> = Api::namespaced(client.clone(), namespace);
    api.delete(name, &DeleteParams::default()).await?;
    tracing::info!(namespace = %namespace, name = %name, "Kubernetes request completed: delete pod");
    Ok(())
}

pub async fn update_images_resource(
    client: &Client,
    namespace: &str,
    kind: &str,
    name: &str,
    containers: Vec<models::ContainerImageInfo>,
) -> Result<(), kube::Error> {
    validate_update_images_input(kind, &containers)?;
    tracing::info!(
        kind = %kind,
        namespace = %namespace,
        name = %name,
        "Sending request to Kubernetes: update container images"
    );
    let patch = build_update_images_patch(&containers);
    let patch_params = PatchParams::default();

    match kind {
        "Deployment" => {
            let api: Api<Deployment> = Api::namespaced(client.clone(), namespace);
            api.patch(name, &patch_params, &Patch::Strategic(&patch))
                .await?;
        }
        "StatefulSet" => {
            let api: Api<StatefulSet> = Api::namespaced(client.clone(), namespace);
            api.patch(name, &patch_params, &Patch::Strategic(&patch))
                .await?;
        }
        "DaemonSet" => {
            let api: Api<DaemonSet> = Api::namespaced(client.clone(), namespace);
            api.patch(name, &patch_params, &Patch::Strategic(&patch))
                .await?;
        }
        "ReplicaSet" => {
            let api: Api<ReplicaSet> = Api::namespaced(client.clone(), namespace);
            api.patch(name, &patch_params, &Patch::Strategic(&patch))
                .await?;
        }
        _ => {
            return Err(bad_request_error(format!(
                "Unsupported update images resource kind: {}",
                kind
            )));
        }
    }
    tracing::info!(
        kind = %kind,
        namespace = %namespace,
        name = %name,
        "Kubernetes request completed: update container images"
    );
    Ok(())
}

pub async fn execute_update_images_resource(
    client: &Client,
    namespace: &str,
    kind: &str,
    name: &str,
    containers: Vec<models::ContainerImageInfo>,
) -> Result<(), String> {
    let res = tokio::time::timeout(
        WORKLOAD_MUTATION_TIMEOUT,
        update_images_resource(client, namespace, kind, name, containers),
    )
    .await;
    format_mutation_result(
        res,
        &format!(
            "Timed out updating images for {} '{}/{}' after 15s",
            kind, namespace, name
        ),
    )
}

pub async fn execute_scale_resource(
    client: &Client,
    namespace: &str,
    kind: &str,
    name: &str,
    replicas: i32,
) -> Result<(), String> {
    let res = tokio::time::timeout(
        WORKLOAD_MUTATION_TIMEOUT,
        scale_resource(client, namespace, kind, name, replicas),
    )
    .await;
    format_mutation_result(
        res,
        &format!(
            "Timed out scaling {} '{}/{}' after 15s",
            kind, namespace, name
        ),
    )
}

pub async fn execute_restart_resource(
    client: &Client,
    namespace: &str,
    kind: &str,
    name: &str,
) -> Result<(), String> {
    let res = tokio::time::timeout(
        WORKLOAD_MUTATION_TIMEOUT,
        redeploy_resource(client, namespace, kind, name),
    )
    .await;
    format_mutation_result(
        res,
        &format!(
            "Timed out restarting {} '{}/{}' after 15s",
            kind, namespace, name
        ),
    )
}

pub async fn execute_restart_pod(
    client: &Client,
    namespace: &str,
    name: &str,
) -> Result<(), String> {
    let res = tokio::time::timeout(
        WORKLOAD_MUTATION_TIMEOUT,
        delete_pod(client, namespace, name),
    )
    .await;
    format_mutation_result(
        res,
        &format!(
            "Timed out restarting Pod '{}/{}' after 15s",
            namespace, name
        ),
    )
}

pub fn map_pod(p: &Pod) -> models::PodInfo {
    let name = p.metadata.name.clone().unwrap_or_default();
    let namespace_name = p.metadata.namespace.clone().unwrap_or_default();

    let status = p
        .status
        .as_ref()
        .and_then(|s| s.phase.clone())
        .unwrap_or_else(|| "Unknown".to_string());

    let age = format_age(&p.metadata.creation_timestamp);

    let node = p.spec.as_ref().and_then(|s| s.node_name.clone());
    let ip = p.status.as_ref().and_then(|s| s.pod_ip.clone());
    let node_ip = p.status.as_ref().and_then(|s| s.host_ip.clone());
    let qos_class = p.status.as_ref().and_then(|s| s.qos_class.clone());

    let controlled_by = p
        .metadata
        .owner_references
        .as_ref()
        .and_then(|owners| owners.first())
        .map(|o| format!("{}/{}", o.kind, o.name));

    let labels = p.metadata.labels.clone().unwrap_or_default();
    let annotations = p.metadata.annotations.clone().unwrap_or_default();

    let mut containers = Vec::new();
    let mut images = Vec::new();
    let mut total_restarts = 0;

    let container_statuses = p
        .status
        .as_ref()
        .and_then(|s| s.container_statuses.as_ref());

    if let Some(spec) = p.spec.as_ref() {
        for c in &spec.containers {
            let c_name = c.name.clone();
            let c_image = c.image.clone().unwrap_or_default();
            if !c_image.is_empty() && !images.contains(&c_image) {
                images.push(c_image.clone());
            }

            let mut status_str = "Waiting".to_string();
            let mut ready_str = "false".to_string();
            let mut restarts = 0;

            if let Some(statuses) = container_statuses
                && let Some(cs) = statuses.iter().find(|s| s.name == c_name)
            {
                ready_str = cs.ready.to_string();
                restarts = cs.restart_count;
                total_restarts += restarts;

                if let Some(state) = &cs.state {
                    if state.running.is_some() {
                        status_str = "Running".to_string();
                    } else if let Some(term) = &state.terminated {
                        let reason = term.reason.as_deref().unwrap_or("Terminated");
                        status_str = format!("Terminated ({})", reason);
                    } else if let Some(waiting) = &state.waiting {
                        status_str = waiting
                            .reason
                            .clone()
                            .unwrap_or_else(|| "Waiting".to_string());
                    }
                }
            }

            let mut ports_str = None;
            if let Some(ports) = &c.ports {
                let port_list: Vec<String> = ports
                    .iter()
                    .map(|port| {
                        format!(
                            "{}/{}",
                            port.container_port,
                            port.protocol.as_deref().unwrap_or("TCP")
                        )
                    })
                    .collect();
                if !port_list.is_empty() {
                    ports_str = Some(port_list.join(", "));
                }
            }

            containers.push(models::PodContainer {
                name: c_name,
                image: c_image,
                status: status_str,
                ready: ready_str,
                restarts,
                ports: ports_str,
            });
        }
    }

    models::PodInfo {
        name,
        namespace: namespace_name,
        status,
        age,
        cpu: None,
        memory: None,
        cpu_cores: None,
        memory_bytes: None,
        cpu_pct: None,
        memory_pct: None,
        node,
        restarts: total_restarts,
        images,
        labels,
        annotations,
        ip,
        node_ip,
        controlled_by,
        qos_class,
        containers,
    }
}

/// Maps Kubernetes `Pod` objects and attaches `PodMetrics` in O(P + M)
/// using borrowed `(name, namespace)` keys.
pub fn aggregate_pods_with_metrics(
    pods: &[Pod],
    metric_items: Option<&[DynamicObject]>,
) -> Vec<models::PodInfo> {
    let metrics_map: HashMap<(&str, &str), models::PodMetricItem> = metric_items
        .unwrap_or(&[])
        .iter()
        .filter_map(|obj| {
            let name = obj.metadata.name.as_deref()?;
            let namespace = obj.metadata.namespace.as_deref().unwrap_or_default();
            let item = crate::kubernetes::metrics::parse_pod_metric_obj(obj)?;
            Some(((name, namespace), item))
        })
        .collect();

    pods.iter()
        .map(|p| {
            let mut info = map_pod(p);
            if let Some(metric) = metrics_map.get(&(info.name.as_str(), info.namespace.as_str())) {
                info.cpu = Some(metric.cpu.clone());
                info.memory = Some(metric.memory.clone());
                info.cpu_cores = metric.cpu_cores;
                info.memory_bytes = metric.memory_bytes;
            }
            info
        })
        .collect()
}

pub async fn list_pods(
    client: &Client,
    namespace: Option<String>,
) -> Result<Vec<models::PodInfo>, kube::Error> {
    let pods: Api<Pod> = if let Some(ref ns) = namespace {
        Api::namespaced(client.clone(), ns)
    } else {
        Api::all(client.clone())
    };

    let gvk = GroupVersionKind::gvk("metrics.k8s.io", "v1beta1", "PodMetrics");
    let ar = ApiResource::from_gvk(&gvk);
    let metrics_api: Api<DynamicObject> = if let Some(ref ns) = namespace {
        Api::namespaced_with(client.clone(), ns, &ar)
    } else {
        Api::all_with(client.clone(), &ar)
    };

    let lp = ListParams::default();
    let (pods_res, metrics_res) = tokio::join!(pods.list(&lp), metrics_api.list(&lp));

    let pod_items = pods_res?;
    let metric_items = match metrics_res {
        Ok(metric_list) => Some(metric_list.items),
        Err(e) => {
            tracing::debug!(
                error = ?e,
                "Could not fetch pod metrics on list (Metrics Server not installed?)"
            );
            None
        }
    };

    Ok(aggregate_pods_with_metrics(
        &pod_items.items,
        metric_items.as_deref(),
    ))
}

pub async fn fetch_pods(
    client: &Client,
    namespace: Option<String>,
) -> Result<Vec<models::PodInfo>, String> {
    match tokio::time::timeout(POD_FETCH_TIMEOUT, list_pods(client, namespace)).await {
        Ok(Ok(list)) => Ok(list),
        Ok(Err(kube::Error::Api(api_err))) => Err(api_err.message),
        Ok(Err(err)) => Err(err.to_string()),
        Err(_) => Err("Timed out fetching pods after 10s".to_string()),
    }
}

pub fn map_deployment(d: &Deployment) -> models::DeploymentInfo {
    let name = d.metadata.name.clone().unwrap_or_default();
    let namespace_name = d.metadata.namespace.clone().unwrap_or_default();

    let age = format_age(&d.metadata.creation_timestamp);

    let desired = d.spec.as_ref().and_then(|s| s.replicas).unwrap_or(0);
    let status_replicas = d.status.as_ref();
    let current = status_replicas.and_then(|s| s.replicas).unwrap_or(0);
    let available = status_replicas
        .and_then(|s| s.available_replicas)
        .unwrap_or(0);
    let up_to_date = status_replicas
        .and_then(|s| s.updated_replicas)
        .unwrap_or(0);

    let replicas = models::Replicas { current, desired };

    let mut status = "Progressing".to_string();
    if (desired == 0 && current == 0) || available == desired {
        status = "Running".to_string();
    } else if let Some(conds) = status_replicas.and_then(|st| st.conditions.as_ref()) {
        for c in conds {
            if c.type_ == "ReplicaFailure" && c.status == "True" {
                status = "Failed".to_string();
            }
        }
    }

    let conditions = status_replicas
        .and_then(|st| st.conditions.as_ref())
        .cloned();

    let mut images = Vec::new();
    let mut containers = Vec::new();
    let mut ports = Vec::new();
    if let Some(spec) = d.spec.as_ref() {
        for c in spec
            .template
            .spec
            .as_ref()
            .map(|s| s.containers.as_slice())
            .unwrap_or(&[])
        {
            if let Some(img) = &c.image {
                images.push(img.clone());
            }
            containers.push(models::ContainerImageInfo {
                name: c.name.clone(),
                image: c.image.clone().unwrap_or_default(),
            });
            if let Some(c_ports) = &c.ports {
                for cp in c_ports {
                    if cp.container_port > 0 && !ports.contains(&cp.container_port) {
                        ports.push(cp.container_port);
                    }
                }
            }
        }
    }

    let strategy = d
        .spec
        .as_ref()
        .and_then(|s| s.strategy.as_ref())
        .and_then(|strt| strt.type_.clone());

    let min_ready_seconds = d
        .spec
        .as_ref()
        .and_then(|s| s.min_ready_seconds)
        .unwrap_or(0);
    let revision_history = d.spec.as_ref().and_then(|s| s.revision_history_limit);
    let paused = d.spec.as_ref().and_then(|s| s.paused).unwrap_or(false);

    let labels = d.metadata.labels.clone().unwrap_or_default();
    let annotations = d.metadata.annotations.clone().unwrap_or_default();

    models::DeploymentInfo {
        kind: "Deployment".to_string(),
        name,
        namespace: namespace_name,
        status,
        conditions,
        replicas,
        available,
        up_to_date,
        age,
        images,
        containers,
        strategy,
        min_ready_seconds,
        revision_history,
        labels,
        annotations,
        ports,
        paused,
    }
}

pub async fn list_deployments(
    client: &Client,
    namespace: Option<String>,
) -> Result<Vec<models::DeploymentInfo>, kube::Error> {
    let api: Api<Deployment> = if let Some(ns) = namespace {
        Api::namespaced(client.clone(), &ns)
    } else {
        Api::all(client.clone())
    };

    let mut list = Vec::new();
    for d in api.list(&ListParams::default()).await? {
        list.push(map_deployment(&d));
    }

    Ok(list)
}

pub async fn fetch_deployments(
    client: &Client,
    namespace: Option<String>,
) -> Result<Vec<models::DeploymentInfo>, String> {
    match tokio::time::timeout(
        DEPLOYMENT_FETCH_TIMEOUT,
        list_deployments(client, namespace),
    )
    .await
    {
        Ok(Ok(list)) => Ok(list),
        Ok(Err(kube::Error::Api(api_err))) => Err(api_err.message),
        Ok(Err(err)) => Err(err.to_string()),
        Err(_) => Err("Timed out fetching deployments after 10s".to_string()),
    }
}

pub fn map_statefulset(ss: &StatefulSet) -> models::StatefulSetInfo {
    let name = ss.metadata.name.clone().unwrap_or_default();
    let namespace_name = ss.metadata.namespace.clone().unwrap_or_default();
    let age = format_age(&ss.metadata.creation_timestamp);

    let desired = ss.spec.as_ref().and_then(|s| s.replicas).unwrap_or(0);
    let status_replicas = ss.status.as_ref();
    let current = status_replicas.and_then(|s| s.ready_replicas).unwrap_or(0);
    let replicas = models::Replicas { current, desired };

    let status = if desired == current {
        "Running".to_string()
    } else {
        "Progressing".to_string()
    };

    let mut images = Vec::new();
    let mut containers = Vec::new();
    if let Some(spec) = ss.spec.as_ref() {
        for c in spec
            .template
            .spec
            .as_ref()
            .map(|s| s.containers.as_slice())
            .unwrap_or(&[])
        {
            if let Some(img) = &c.image {
                images.push(img.clone());
            }
            containers.push(models::ContainerImageInfo {
                name: c.name.clone(),
                image: c.image.clone().unwrap_or_default(),
            });
        }
    }

    let labels = ss.metadata.labels.clone().unwrap_or_default();
    let annotations = ss.metadata.annotations.clone().unwrap_or_default();

    models::StatefulSetInfo {
        kind: "StatefulSet".to_string(),
        name,
        namespace: namespace_name,
        status,
        replicas,
        age,
        images,
        containers,
        labels,
        annotations,
    }
}

pub async fn list_statefulsets(
    client: &Client,
    namespace: Option<String>,
) -> Result<Vec<models::StatefulSetInfo>, kube::Error> {
    let api: Api<StatefulSet> = if let Some(ns) = namespace {
        Api::namespaced(client.clone(), &ns)
    } else {
        Api::all(client.clone())
    };

    let mut list = Vec::new();
    for ss in api.list(&ListParams::default()).await? {
        list.push(map_statefulset(&ss));
    }

    Ok(list)
}

pub async fn fetch_statefulsets(
    client: &Client,
    namespace: Option<String>,
) -> Result<Vec<models::StatefulSetInfo>, String> {
    match tokio::time::timeout(
        STATEFULSET_FETCH_TIMEOUT,
        list_statefulsets(client, namespace),
    )
    .await
    {
        Ok(Ok(list)) => Ok(list),
        Ok(Err(kube::Error::Api(api_err))) => Err(api_err.message),
        Ok(Err(err)) => Err(err.to_string()),
        Err(_) => Err("Timed out fetching statefulsets after 10s".to_string()),
    }
}

pub fn map_daemonset(ds: &DaemonSet) -> models::DaemonSetInfo {
    let name = ds.metadata.name.clone().unwrap_or_default();
    let namespace_name = ds.metadata.namespace.clone().unwrap_or_default();
    let age = format_age(&ds.metadata.creation_timestamp);

    let status_ds = ds.status.as_ref();
    let desired = status_ds.map(|s| s.desired_number_scheduled).unwrap_or(0);
    let current = status_ds.map(|s| s.current_number_scheduled).unwrap_or(0);
    let ready = status_ds.map(|s| s.number_ready).unwrap_or(0);
    let up_to_date = status_ds
        .and_then(|s| s.updated_number_scheduled)
        .unwrap_or(0);
    let available = status_ds.and_then(|s| s.number_available).unwrap_or(0);

    let replicas = models::DaemonSetReplicas {
        desired,
        current,
        ready,
        up_to_date,
        available,
    };

    let status = if desired == ready {
        "Running".to_string()
    } else {
        "Progressing".to_string()
    };

    let mut images = Vec::new();
    let mut containers = Vec::new();
    if let Some(spec) = ds.spec.as_ref() {
        for c in spec
            .template
            .spec
            .as_ref()
            .map(|s| s.containers.as_slice())
            .unwrap_or(&[])
        {
            if let Some(img) = &c.image {
                images.push(img.clone());
            }
            containers.push(models::ContainerImageInfo {
                name: c.name.clone(),
                image: c.image.clone().unwrap_or_default(),
            });
        }
    }

    let labels = ds.metadata.labels.clone().unwrap_or_default();
    let annotations = ds.metadata.annotations.clone().unwrap_or_default();

    models::DaemonSetInfo {
        kind: "DaemonSet".to_string(),
        name,
        namespace: namespace_name,
        status,
        replicas,
        age,
        images,
        containers,
        labels,
        annotations,
    }
}

pub async fn list_daemonsets(
    client: &Client,
    namespace: Option<String>,
) -> Result<Vec<models::DaemonSetInfo>, kube::Error> {
    let api: Api<DaemonSet> = if let Some(ns) = namespace {
        Api::namespaced(client.clone(), &ns)
    } else {
        Api::all(client.clone())
    };

    let mut list = Vec::new();
    for ds in api.list(&ListParams::default()).await? {
        list.push(map_daemonset(&ds));
    }

    Ok(list)
}

pub async fn fetch_daemonsets(
    client: &Client,
    namespace: Option<String>,
) -> Result<Vec<models::DaemonSetInfo>, String> {
    match tokio::time::timeout(DAEMONSET_FETCH_TIMEOUT, list_daemonsets(client, namespace)).await {
        Ok(Ok(list)) => Ok(list),
        Ok(Err(kube::Error::Api(api_err))) => Err(api_err.message),
        Ok(Err(err)) => Err(err.to_string()),
        Err(_) => Err("Timed out fetching daemonsets after 10s".to_string()),
    }
}

pub fn map_replicaset(rs: &ReplicaSet) -> models::ReplicaSetInfo {
    let name = rs.metadata.name.clone().unwrap_or_default();
    let namespace_name = rs.metadata.namespace.clone().unwrap_or_default();
    let age = format_age(&rs.metadata.creation_timestamp);

    let desired = rs.spec.as_ref().and_then(|s| s.replicas).unwrap_or(0);
    let status_rs = rs.status.as_ref();
    let current = status_rs.and_then(|s| s.ready_replicas).unwrap_or(0);
    let replicas = models::Replicas { current, desired };

    let status = if desired == current {
        "Running".to_string()
    } else {
        "Progressing".to_string()
    };

    let mut images = Vec::new();
    let mut containers = Vec::new();
    if let Some(template) = rs.spec.as_ref().and_then(|spec| spec.template.as_ref()) {
        for c in template
            .spec
            .as_ref()
            .map(|s| s.containers.as_slice())
            .unwrap_or(&[])
        {
            if let Some(img) = &c.image {
                images.push(img.clone());
            }
            containers.push(models::ContainerImageInfo {
                name: c.name.clone(),
                image: c.image.clone().unwrap_or_default(),
            });
        }
    }

    let labels = rs.metadata.labels.clone().unwrap_or_default();
    let annotations = rs.metadata.annotations.clone().unwrap_or_default();

    models::ReplicaSetInfo {
        kind: "ReplicaSet".to_string(),
        name,
        namespace: namespace_name,
        status,
        replicas,
        age,
        images,
        containers,
        labels,
        annotations,
    }
}

pub async fn list_replicasets(
    client: &Client,
    namespace: Option<String>,
) -> Result<Vec<models::ReplicaSetInfo>, kube::Error> {
    let api: Api<ReplicaSet> = if let Some(ns) = namespace {
        Api::namespaced(client.clone(), &ns)
    } else {
        Api::all(client.clone())
    };

    let mut list = Vec::new();
    for rs in api.list(&ListParams::default()).await? {
        list.push(map_replicaset(&rs));
    }

    Ok(list)
}

pub async fn fetch_replicasets(
    client: &Client,
    namespace: Option<String>,
) -> Result<Vec<models::ReplicaSetInfo>, String> {
    match tokio::time::timeout(
        REPLICASET_FETCH_TIMEOUT,
        list_replicasets(client, namespace),
    )
    .await
    {
        Ok(Ok(list)) => Ok(list),
        Ok(Err(kube::Error::Api(api_err))) => Err(api_err.message),
        Ok(Err(err)) => Err(err.to_string()),
        Err(_) => Err("Timed out fetching replicasets after 10s".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use k8s_openapi::api::apps::v1::{
        DaemonSet, DaemonSetSpec, DaemonSetStatus, DeploymentCondition, DeploymentSpec,
        DeploymentStatus, DeploymentStrategy, ReplicaSet, ReplicaSetSpec, ReplicaSetStatus,
        StatefulSet, StatefulSetSpec, StatefulSetStatus,
    };
    use k8s_openapi::api::core::v1::{Container, ContainerPort, PodSpec, PodTemplateSpec};
    use k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta;

    #[test]
    fn test_map_deployment_populates_paused_flag() {
        let active = Deployment {
            metadata: ObjectMeta {
                name: Some("api".to_string()),
                namespace: Some("prod".to_string()),
                ..Default::default()
            },
            spec: Some(DeploymentSpec::default()),
            status: None,
        };
        assert!(!map_deployment(&active).paused);

        let paused = Deployment {
            metadata: ObjectMeta {
                name: Some("api".to_string()),
                namespace: Some("prod".to_string()),
                ..Default::default()
            },
            spec: Some(DeploymentSpec {
                paused: Some(true),
                ..Default::default()
            }),
            status: None,
        };
        assert!(map_deployment(&paused).paused);
    }

    #[test]
    fn test_map_deployment_status_and_replicas() {
        let running = Deployment {
            metadata: ObjectMeta {
                name: Some("api".to_string()),
                namespace: Some("prod".to_string()),
                ..Default::default()
            },
            spec: Some(DeploymentSpec {
                replicas: Some(3),
                strategy: Some(DeploymentStrategy {
                    type_: Some("RollingUpdate".to_string()),
                    ..Default::default()
                }),
                template: PodTemplateSpec {
                    spec: Some(PodSpec {
                        containers: vec![Container {
                            name: "api".to_string(),
                            image: Some("ghcr.io/org/api:v1.2.3".to_string()),
                            ..Default::default()
                        }],
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                ..Default::default()
            }),
            status: Some(DeploymentStatus {
                replicas: Some(3),
                available_replicas: Some(3),
                updated_replicas: Some(3),
                ..Default::default()
            }),
        };

        let mapped = map_deployment(&running);
        assert_eq!(mapped.kind, "Deployment");
        assert_eq!(mapped.name, "api");
        assert_eq!(mapped.namespace, "prod");
        assert_eq!(mapped.status, "Running");
        assert_eq!(mapped.replicas.current, 3);
        assert_eq!(mapped.replicas.desired, 3);
        assert_eq!(mapped.available, 3);
        assert_eq!(mapped.up_to_date, 3);
        assert_eq!(mapped.strategy.as_deref(), Some("RollingUpdate"));
        assert_eq!(mapped.images, vec!["ghcr.io/org/api:v1.2.3"]);

        let scaled_to_zero = Deployment {
            metadata: ObjectMeta {
                name: Some("worker".to_string()),
                namespace: Some("prod".to_string()),
                ..Default::default()
            },
            spec: Some(DeploymentSpec {
                replicas: Some(0),
                ..Default::default()
            }),
            status: Some(DeploymentStatus {
                replicas: Some(0),
                available_replicas: Some(0),
                updated_replicas: Some(0),
                ..Default::default()
            }),
        };
        assert_eq!(map_deployment(&scaled_to_zero).status, "Running");

        let progressing = Deployment {
            metadata: ObjectMeta {
                name: Some("web".to_string()),
                namespace: Some("prod".to_string()),
                ..Default::default()
            },
            spec: Some(DeploymentSpec {
                replicas: Some(2),
                ..Default::default()
            }),
            status: Some(DeploymentStatus {
                replicas: Some(2),
                available_replicas: Some(1),
                updated_replicas: Some(1),
                ..Default::default()
            }),
        };
        assert_eq!(map_deployment(&progressing).status, "Progressing");

        let failed = Deployment {
            metadata: ObjectMeta {
                name: Some("broken".to_string()),
                namespace: Some("prod".to_string()),
                ..Default::default()
            },
            spec: Some(DeploymentSpec {
                replicas: Some(2),
                ..Default::default()
            }),
            status: Some(DeploymentStatus {
                replicas: Some(1),
                available_replicas: Some(0),
                conditions: Some(vec![DeploymentCondition {
                    type_: "ReplicaFailure".to_string(),
                    status: "True".to_string(),
                    ..Default::default()
                }]),
                ..Default::default()
            }),
        };
        assert_eq!(map_deployment(&failed).status, "Failed");
    }

    #[test]
    fn test_map_deployment_conditions() {
        let dep = Deployment {
            metadata: ObjectMeta {
                name: Some("test-deploy".to_string()),
                namespace: Some("default".to_string()),
                ..Default::default()
            },
            status: Some(DeploymentStatus {
                conditions: Some(vec![
                    DeploymentCondition {
                        type_: "Available".to_string(),
                        status: "True".to_string(),
                        reason: Some("MinimumReplicasAvailable".to_string()),
                        message: Some("Deployment has minimum availability.".to_string()),
                        last_transition_time: None,
                        last_update_time: None,
                    },
                    DeploymentCondition {
                        type_: "Progressing".to_string(),
                        status: "True".to_string(),
                        reason: Some("NewReplicaSetAvailable".to_string()),
                        message: Some("ReplicaSet is progressing.".to_string()),
                        last_transition_time: None,
                        last_update_time: None,
                    },
                ]),
                ..Default::default()
            }),
            ..Default::default()
        };

        let mapped = map_deployment(&dep);
        assert_eq!(mapped.name, "test-deploy");
        assert_eq!(mapped.kind, "Deployment");
        let conditions = mapped
            .conditions
            .as_ref()
            .expect("conditions should be present");
        assert_eq!(conditions.len(), 2);
        assert_eq!(conditions[0].type_, "Available");
        assert_eq!(conditions[0].status, "True");
        assert_eq!(
            conditions[0].reason.as_deref(),
            Some("MinimumReplicasAvailable")
        );
        assert_eq!(conditions[1].type_, "Progressing");
    }

    #[test]
    fn test_map_deployment_ports() {
        let dep = Deployment {
            metadata: ObjectMeta {
                name: Some("web-app".to_string()),
                namespace: Some("default".to_string()),
                ..Default::default()
            },
            spec: Some(DeploymentSpec {
                template: PodTemplateSpec {
                    spec: Some(PodSpec {
                        containers: vec![
                            Container {
                                name: "nginx".to_string(),
                                ports: Some(vec![
                                    ContainerPort {
                                        container_port: 80,
                                        protocol: Some("TCP".to_string()),
                                        ..Default::default()
                                    },
                                    ContainerPort {
                                        container_port: 443,
                                        protocol: Some("TCP".to_string()),
                                        ..Default::default()
                                    },
                                ]),
                                ..Default::default()
                            },
                            Container {
                                name: "sidecar".to_string(),
                                ports: Some(vec![
                                    ContainerPort {
                                        container_port: 80,
                                        protocol: Some("TCP".to_string()),
                                        ..Default::default()
                                    },
                                    ContainerPort {
                                        container_port: 9090,
                                        protocol: Some("TCP".to_string()),
                                        ..Default::default()
                                    },
                                ]),
                                ..Default::default()
                            },
                        ],
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                ..Default::default()
            }),
            ..Default::default()
        };

        let mapped = map_deployment(&dep);
        assert_eq!(mapped.name, "web-app");
        assert_eq!(mapped.kind, "Deployment");
        assert_eq!(mapped.ports, vec![80, 443, 9090]);
    }

    #[test]
    fn test_map_deployment_no_ports() {
        let dep = Deployment {
            metadata: ObjectMeta {
                name: Some("no-ports".to_string()),
                namespace: Some("default".to_string()),
                ..Default::default()
            },
            ..Default::default()
        };

        let mapped = map_deployment(&dep);
        assert_eq!(mapped.ports, Vec::<i32>::new());
    }

    #[test]
    fn test_map_pod_status_containers_and_metadata() {
        use k8s_openapi::api::core::v1::{
            ContainerState, ContainerStateRunning, ContainerStateWaiting, ContainerStatus, PodSpec,
            PodStatus,
        };
        use k8s_openapi::apimachinery::pkg::apis::meta::v1::OwnerReference;
        use std::collections::BTreeMap;

        let mut labels = BTreeMap::new();
        labels.insert("app".to_string(), "web".to_string());
        let mut annotations = BTreeMap::new();
        annotations.insert("owner".to_string(), "platform".to_string());

        let pod = Pod {
            metadata: ObjectMeta {
                name: Some("web-abc-123".to_string()),
                namespace: Some("prod".to_string()),
                labels: Some(labels),
                annotations: Some(annotations),
                owner_references: Some(vec![OwnerReference {
                    kind: "ReplicaSet".to_string(),
                    name: "web-abc".to_string(),
                    ..Default::default()
                }]),
                ..Default::default()
            },
            spec: Some(PodSpec {
                node_name: Some("node-1".to_string()),
                containers: vec![
                    Container {
                        name: "app".to_string(),
                        image: Some("nginx:1.25".to_string()),
                        ports: Some(vec![ContainerPort {
                            container_port: 8080,
                            protocol: Some("TCP".to_string()),
                            ..Default::default()
                        }]),
                        ..Default::default()
                    },
                    Container {
                        name: "sidecar".to_string(),
                        image: Some("envoy:1.29".to_string()),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            }),
            status: Some(PodStatus {
                phase: Some("Running".to_string()),
                pod_ip: Some("10.0.0.42".to_string()),
                host_ip: Some("192.168.1.10".to_string()),
                qos_class: Some("Burstable".to_string()),
                container_statuses: Some(vec![
                    ContainerStatus {
                        name: "app".to_string(),
                        ready: true,
                        restart_count: 0,
                        state: Some(ContainerState {
                            running: Some(ContainerStateRunning::default()),
                            ..Default::default()
                        }),
                        ..Default::default()
                    },
                    ContainerStatus {
                        name: "sidecar".to_string(),
                        ready: false,
                        restart_count: 3,
                        state: Some(ContainerState {
                            waiting: Some(ContainerStateWaiting {
                                reason: Some("CrashLoopBackOff".to_string()),
                                ..Default::default()
                            }),
                            ..Default::default()
                        }),
                        ..Default::default()
                    },
                ]),
                ..Default::default()
            }),
        };

        let mapped = map_pod(&pod);
        assert_eq!(mapped.name, "web-abc-123");
        assert_eq!(mapped.namespace, "prod");
        assert_eq!(mapped.status, "Running");
        assert_eq!(mapped.ip.as_deref(), Some("10.0.0.42"));
        assert_eq!(mapped.node_ip.as_deref(), Some("192.168.1.10"));
        assert_eq!(mapped.node.as_deref(), Some("node-1"));
        assert_eq!(mapped.controlled_by.as_deref(), Some("ReplicaSet/web-abc"));
        assert_eq!(mapped.qos_class.as_deref(), Some("Burstable"));
        assert_eq!(mapped.restarts, 3);
        assert_eq!(mapped.images, vec!["nginx:1.25", "envoy:1.29"]);
        assert_eq!(mapped.labels.get("app").map(String::as_str), Some("web"));
        assert_eq!(
            mapped.annotations.get("owner").map(String::as_str),
            Some("platform")
        );
        assert_eq!(mapped.containers.len(), 2);
        assert_eq!(mapped.containers[0].ready, "true");
        assert_eq!(mapped.containers[0].status, "Running");
        assert_eq!(mapped.containers[0].ports.as_deref(), Some("8080/TCP"));
        assert_eq!(mapped.containers[1].ready, "false");
        assert_eq!(mapped.containers[1].status, "CrashLoopBackOff");
        assert_eq!(mapped.containers[1].restarts, 3);
        assert_eq!(mapped.containers[1].ports, None);
    }

    #[test]
    fn test_map_pod_defaults_missing_fields() {
        let pod = Pod {
            metadata: ObjectMeta {
                name: Some("bare-pod".to_string()),
                namespace: Some("default".to_string()),
                ..Default::default()
            },
            ..Default::default()
        };

        let mapped = map_pod(&pod);
        assert_eq!(mapped.name, "bare-pod");
        assert_eq!(mapped.namespace, "default");
        assert_eq!(mapped.status, "Unknown");
        assert_eq!(mapped.restarts, 0);
        assert_eq!(mapped.node, None);
        assert_eq!(mapped.ip, None);
        assert!(mapped.containers.is_empty());
    }

    #[test]
    fn test_map_statefulset_status_replicas_and_containers() {
        let mut labels = std::collections::BTreeMap::new();
        labels.insert("app".to_string(), "redis".to_string());
        let mut annotations = std::collections::BTreeMap::new();
        annotations.insert("owner".to_string(), "data-platform".to_string());

        let running = StatefulSet {
            metadata: ObjectMeta {
                name: Some("redis-cluster".to_string()),
                namespace: Some("cache".to_string()),
                labels: Some(labels),
                annotations: Some(annotations),
                ..Default::default()
            },
            spec: Some(StatefulSetSpec {
                replicas: Some(3),
                template: PodTemplateSpec {
                    spec: Some(PodSpec {
                        containers: vec![
                            Container {
                                name: "redis".to_string(),
                                image: Some("redis:7.2".to_string()),
                                ..Default::default()
                            },
                            Container {
                                name: "metrics".to_string(),
                                image: Some("redis-exporter:1.0".to_string()),
                                ..Default::default()
                            },
                        ],
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                ..Default::default()
            }),
            status: Some(StatefulSetStatus {
                ready_replicas: Some(3),
                ..Default::default()
            }),
        };

        let mapped_running = map_statefulset(&running);
        assert_eq!(mapped_running.kind, "StatefulSet");
        assert_eq!(mapped_running.name, "redis-cluster");
        assert_eq!(mapped_running.namespace, "cache");
        assert_eq!(mapped_running.status, "Running");
        assert_eq!(mapped_running.replicas.current, 3);
        assert_eq!(mapped_running.replicas.desired, 3);
        assert_eq!(
            mapped_running.images,
            vec!["redis:7.2", "redis-exporter:1.0"]
        );
        assert_eq!(
            mapped_running.containers,
            vec![
                models::ContainerImageInfo {
                    name: "redis".to_string(),
                    image: "redis:7.2".to_string(),
                },
                models::ContainerImageInfo {
                    name: "metrics".to_string(),
                    image: "redis-exporter:1.0".to_string(),
                },
            ]
        );
        assert_eq!(
            mapped_running.labels.get("app").map(String::as_str),
            Some("redis")
        );
        assert_eq!(
            mapped_running.annotations.get("owner").map(String::as_str),
            Some("data-platform")
        );

        let progressing = StatefulSet {
            status: Some(StatefulSetStatus {
                ready_replicas: Some(1),
                ..Default::default()
            }),
            ..running
        };
        let mapped_progressing = map_statefulset(&progressing);
        assert_eq!(mapped_progressing.status, "Progressing");
        assert_eq!(mapped_progressing.replicas.current, 1);
        assert_eq!(mapped_progressing.replicas.desired, 3);
    }

    #[test]
    fn test_map_statefulset_defaults_missing_fields() {
        let ss = StatefulSet {
            metadata: ObjectMeta {
                name: Some("bare-sts".to_string()),
                namespace: Some("default".to_string()),
                ..Default::default()
            },
            ..Default::default()
        };

        let mapped = map_statefulset(&ss);
        assert_eq!(mapped.kind, "StatefulSet");
        assert_eq!(mapped.name, "bare-sts");
        assert_eq!(mapped.namespace, "default");
        assert_eq!(mapped.status, "Running");
        assert_eq!(mapped.replicas.current, 0);
        assert_eq!(mapped.replicas.desired, 0);
        assert!(mapped.images.is_empty());
        assert!(mapped.containers.is_empty());
    }

    #[test]
    fn test_map_daemonset_status_replicas_and_containers() {
        let mut labels = std::collections::BTreeMap::new();
        labels.insert("app".to_string(), "fluent-bit".to_string());
        let mut annotations = std::collections::BTreeMap::new();
        annotations.insert("owner".to_string(), "observability".to_string());

        let running = DaemonSet {
            metadata: ObjectMeta {
                name: Some("fluent-bit".to_string()),
                namespace: Some("logging".to_string()),
                labels: Some(labels),
                annotations: Some(annotations),
                ..Default::default()
            },
            spec: Some(DaemonSetSpec {
                template: PodTemplateSpec {
                    spec: Some(PodSpec {
                        containers: vec![
                            Container {
                                name: "fluent-bit".to_string(),
                                image: Some("fluent/fluent-bit:3.0".to_string()),
                                ..Default::default()
                            },
                            Container {
                                name: "reloader".to_string(),
                                image: Some("ghcr.io/org/config-reloader:1.2".to_string()),
                                ..Default::default()
                            },
                        ],
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                ..Default::default()
            }),
            status: Some(DaemonSetStatus {
                desired_number_scheduled: 3,
                current_number_scheduled: 3,
                number_ready: 3,
                updated_number_scheduled: Some(3),
                number_available: Some(3),
                ..Default::default()
            }),
        };

        let mapped_running = map_daemonset(&running);
        assert_eq!(mapped_running.kind, "DaemonSet");
        assert_eq!(mapped_running.name, "fluent-bit");
        assert_eq!(mapped_running.namespace, "logging");
        assert_eq!(mapped_running.status, "Running");
        assert_eq!(mapped_running.replicas.desired, 3);
        assert_eq!(mapped_running.replicas.current, 3);
        assert_eq!(mapped_running.replicas.ready, 3);
        assert_eq!(mapped_running.replicas.up_to_date, 3);
        assert_eq!(mapped_running.replicas.available, 3);
        assert_eq!(
            mapped_running.images,
            vec!["fluent/fluent-bit:3.0", "ghcr.io/org/config-reloader:1.2"]
        );
        assert_eq!(
            mapped_running.containers,
            vec![
                models::ContainerImageInfo {
                    name: "fluent-bit".to_string(),
                    image: "fluent/fluent-bit:3.0".to_string(),
                },
                models::ContainerImageInfo {
                    name: "reloader".to_string(),
                    image: "ghcr.io/org/config-reloader:1.2".to_string(),
                },
            ]
        );
        assert_eq!(
            mapped_running.labels.get("app").map(String::as_str),
            Some("fluent-bit")
        );
        assert_eq!(
            mapped_running.annotations.get("owner").map(String::as_str),
            Some("observability")
        );

        let progressing = DaemonSet {
            status: Some(DaemonSetStatus {
                desired_number_scheduled: 4,
                current_number_scheduled: 4,
                number_ready: 2,
                updated_number_scheduled: Some(3),
                number_available: Some(2),
                ..Default::default()
            }),
            ..running
        };
        let mapped_progressing = map_daemonset(&progressing);
        assert_eq!(mapped_progressing.status, "Progressing");
        assert_eq!(mapped_progressing.replicas.desired, 4);
        assert_eq!(mapped_progressing.replicas.current, 4);
        assert_eq!(mapped_progressing.replicas.ready, 2);
        assert_eq!(mapped_progressing.replicas.up_to_date, 3);
        assert_eq!(mapped_progressing.replicas.available, 2);
    }

    #[test]
    fn test_map_daemonset_defaults_missing_fields() {
        let ds = DaemonSet {
            metadata: ObjectMeta {
                name: Some("bare-ds".to_string()),
                namespace: Some("default".to_string()),
                ..Default::default()
            },
            ..Default::default()
        };

        let mapped = map_daemonset(&ds);
        assert_eq!(mapped.kind, "DaemonSet");
        assert_eq!(mapped.name, "bare-ds");
        assert_eq!(mapped.namespace, "default");
        assert_eq!(mapped.status, "Running");
        assert_eq!(mapped.replicas.desired, 0);
        assert_eq!(mapped.replicas.current, 0);
        assert_eq!(mapped.replicas.ready, 0);
        assert_eq!(mapped.replicas.up_to_date, 0);
        assert_eq!(mapped.replicas.available, 0);
        assert!(mapped.images.is_empty());
        assert!(mapped.containers.is_empty());
        assert!(mapped.labels.is_empty());
        assert!(mapped.annotations.is_empty());
    }

    #[test]
    fn test_map_replicaset_status_replicas_and_containers() {
        let mut labels = std::collections::BTreeMap::new();
        labels.insert("app".to_string(), "web".to_string());
        let mut annotations = std::collections::BTreeMap::new();
        annotations.insert("owner".to_string(), "frontend".to_string());

        let running = ReplicaSet {
            metadata: ObjectMeta {
                name: Some("web-7f8b9c".to_string()),
                namespace: Some("prod".to_string()),
                labels: Some(labels),
                annotations: Some(annotations),
                ..Default::default()
            },
            spec: Some(ReplicaSetSpec {
                replicas: Some(3),
                template: Some(PodTemplateSpec {
                    spec: Some(PodSpec {
                        containers: vec![Container {
                            name: "nginx".to_string(),
                            image: Some("nginx:1.25".to_string()),
                            ..Default::default()
                        }],
                        ..Default::default()
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            status: Some(ReplicaSetStatus {
                ready_replicas: Some(3),
                ..Default::default()
            }),
        };

        let mapped_running = map_replicaset(&running);
        assert_eq!(mapped_running.kind, "ReplicaSet");
        assert_eq!(mapped_running.name, "web-7f8b9c");
        assert_eq!(mapped_running.namespace, "prod");
        assert_eq!(mapped_running.status, "Running");
        assert_eq!(mapped_running.replicas.current, 3);
        assert_eq!(mapped_running.replicas.desired, 3);
        assert_eq!(mapped_running.images, vec!["nginx:1.25"]);
        assert_eq!(mapped_running.containers.len(), 1);
        assert_eq!(
            mapped_running.containers[0],
            models::ContainerImageInfo {
                name: "nginx".to_string(),
                image: "nginx:1.25".to_string(),
            }
        );
        assert_eq!(
            mapped_running.labels.get("app").map(String::as_str),
            Some("web")
        );
        assert_eq!(
            mapped_running.annotations.get("owner").map(String::as_str),
            Some("frontend")
        );

        let progressing = ReplicaSet {
            metadata: ObjectMeta {
                name: Some("web-rolling".to_string()),
                namespace: Some("prod".to_string()),
                ..Default::default()
            },
            spec: Some(ReplicaSetSpec {
                replicas: Some(3),
                template: None,
                ..Default::default()
            }),
            status: Some(ReplicaSetStatus {
                ready_replicas: Some(1),
                ..Default::default()
            }),
        };

        let mapped_progressing = map_replicaset(&progressing);
        assert_eq!(mapped_progressing.status, "Progressing");
        assert_eq!(mapped_progressing.replicas.current, 1);
        assert_eq!(mapped_progressing.replicas.desired, 3);
        assert!(mapped_progressing.images.is_empty());
        assert!(mapped_progressing.containers.is_empty());
    }

    #[test]
    fn test_build_scale_patch_sets_spec_replicas() {
        assert_eq!(
            build_scale_patch(3),
            serde_json::json!({ "spec": { "replicas": 3 } })
        );
        assert_eq!(
            build_scale_patch(0),
            serde_json::json!({ "spec": { "replicas": 0 } })
        );
    }

    #[test]
    fn test_build_restart_patch_sets_restarted_at_annotation() {
        let ts = "2026-11-25T12:00:00Z";
        assert_eq!(
            build_restart_patch(ts),
            serde_json::json!({
                "spec": {
                    "template": {
                        "metadata": {
                            "annotations": {
                                "kubectl.kubernetes.io/restartedAt": ts
                            }
                        }
                    }
                }
            })
        );
    }

    #[test]
    fn test_validate_scale_input_rejects_negative_and_unsupported_kind() {
        assert!(validate_scale_input("Deployment", 0).is_ok());
        assert!(validate_scale_input("StatefulSet", 3).is_ok());
        assert!(validate_scale_input("ReplicaSet", 1).is_ok());

        let neg_err = validate_scale_input("Deployment", -1).unwrap_err();
        assert!(matches!(
            neg_err,
            kube::Error::Api(ref e) if e.code == 400 && e.reason == "BadRequest"
        ));

        let kind_err = validate_scale_input("DaemonSet", 2).unwrap_err();
        assert!(matches!(
            kind_err,
            kube::Error::Api(ref e) if e.code == 400 && e.reason == "BadRequest"
        ));
    }

    #[test]
    fn test_aggregate_pods_with_metrics_handles_120_pods_and_missing_metrics() {
        let gvk = GroupVersionKind::gvk("metrics.k8s.io", "v1beta1", "PodMetrics");
        let ar = ApiResource::from_gvk(&gvk);
        let namespaces = ["ns-a", "ns-b"];

        let pods: Vec<Pod> = (0..120)
            .map(|i| Pod {
                metadata: ObjectMeta {
                    name: Some(format!("pod-{}", i / 2)),
                    namespace: Some(namespaces[i % 2].to_string()),
                    ..Default::default()
                },
                ..Default::default()
            })
            .collect();

        let metric_items: Vec<DynamicObject> = (0..60)
            .map(|i| {
                let mut obj = DynamicObject::new(&format!("pod-{}", i / 2), &ar);
                obj.metadata.namespace = Some(namespaces[i % 2].to_string());
                obj.data = serde_json::json!({
                    "containers": [{
                        "name": "app",
                        "usage": { "cpu": "100m", "memory": "128Mi" }
                    }]
                });
                obj
            })
            .collect();

        let aggregated = aggregate_pods_with_metrics(&pods, Some(&metric_items));
        assert_eq!(aggregated.len(), 120);
        for (i, pod) in aggregated.iter().enumerate() {
            if i < 60 {
                assert_eq!(pod.cpu.as_deref(), Some("100m"));
                assert_eq!(pod.memory.as_deref(), Some("128Mi"));
                assert!(pod.cpu_cores.is_some());
                assert!(pod.memory_bytes.is_some());
            } else {
                assert_eq!(pod.cpu, None);
                assert_eq!(pod.memory, None);
            }
        }

        let no_metrics = aggregate_pods_with_metrics(&pods[..2], None);
        assert_eq!(no_metrics.len(), 2);
        assert!(no_metrics.iter().all(|p| p.cpu.is_none() && p.memory.is_none()));
    }

    #[test]
    fn test_build_update_images_patch_formats_strategic_container_patch() {
        let containers = vec![models::ContainerImageInfo {
            name: "app".to_string(),
            image: "nginx:1.27".to_string(),
        }];
        assert_eq!(
            build_update_images_patch(&containers),
            serde_json::json!({
                "spec": {
                    "template": {
                        "spec": {
                            "containers": [{
                                "name": "app",
                                "image": "nginx:1.27"
                            }]
                        }
                    }
                }
            })
        );
    }

    #[test]
    fn test_validate_update_images_input_accepts_supported_workloads() {
        let containers = vec![models::ContainerImageInfo {
            name: "app".to_string(),
            image: "nginx:1.27".to_string(),
        }];
        for kind in ["Deployment", "StatefulSet", "DaemonSet", "ReplicaSet"] {
            assert!(
                validate_update_images_input(kind, &containers).is_ok(),
                "expected {kind} to be accepted"
            );
        }
    }

    #[test]
    fn test_validate_update_images_input_rejects_invalid_kind_empty_containers_or_blank_image() {
        let valid_containers = vec![models::ContainerImageInfo {
            name: "app".to_string(),
            image: "nginx:1.27".to_string(),
        }];
        assert!(matches!(
            validate_update_images_input("Job", &valid_containers),
            Err(kube::Error::Api(ref e)) if e.code == 400 && e.reason == "BadRequest"
        ));
        assert!(matches!(
            validate_update_images_input("Deployment", &[]),
            Err(kube::Error::Api(ref e)) if e.code == 400 && e.reason == "BadRequest"
        ));
        assert!(matches!(
            validate_update_images_input(
                "Deployment",
                &[models::ContainerImageInfo {
                    name: "   ".to_string(),
                    image: "nginx:1.27".to_string(),
                }]
            ),
            Err(kube::Error::Api(ref e)) if e.code == 400 && e.reason == "BadRequest"
        ));
        assert!(matches!(
            validate_update_images_input(
                "Deployment",
                &[models::ContainerImageInfo {
                    name: "app".to_string(),
                    image: "".to_string(),
                }]
            ),
            Err(kube::Error::Api(ref e)) if e.code == 400 && e.reason == "BadRequest"
        ));
        assert!(matches!(
            validate_update_images_input(
                "Deployment",
                &[models::ContainerImageInfo {
                    name: "app".to_string(),
                    image: "nginx 1.27".to_string(),
                }]
            ),
            Err(kube::Error::Api(ref e)) if e.code == 400 && e.reason == "BadRequest"
        ));
    }
}
