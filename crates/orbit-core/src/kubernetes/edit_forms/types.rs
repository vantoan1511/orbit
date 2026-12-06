use serde_json::Value;

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditMode {
    Form,
    Yaml,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyValueEntry {
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigMapFormValues {
    pub data: Vec<KeyValueEntry>,
    pub labels: Vec<KeyValueEntry>,
    pub annotations: Vec<KeyValueEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretFormValues {
    pub secret_type: String,
    pub data: Vec<KeyValueEntry>,
    pub preserved_binary_data: std::collections::BTreeMap<String, String>,
    pub labels: Vec<KeyValueEntry>,
    pub annotations: Vec<KeyValueEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamespaceFormValues {
    pub name: String,
    pub status_phase: String,
    pub finalizers: Vec<String>,
    pub labels: Vec<KeyValueEntry>,
    pub annotations: Vec<KeyValueEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PvFormValues {
    pub name: String,
    pub capacity: String,
    pub access_modes: Vec<String>,
    pub reclaim_policy: String,
    pub storage_class_name: String,
    pub volume_mode: String,
    pub mount_options: Vec<String>,
    pub finalizers: Vec<String>,
    pub labels: Vec<KeyValueEntry>,
    pub annotations: Vec<KeyValueEntry>,
    pub source_summary: String,
    pub claim_ref_summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PvcFormValues {
    pub name: String,
    pub namespace: String,
    pub initial_storage_request: String,
    pub storage_request: String,
    pub access_modes: Vec<String>,
    pub storage_class_name: String,
    pub volume_name: String,
    pub volume_mode: String,
    pub labels: Vec<KeyValueEntry>,
    pub annotations: Vec<KeyValueEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageClassFormValues {
    pub name: String,
    pub provisioner: String,
    pub reclaim_policy: String,
    pub volume_binding_mode: String,
    pub is_default_class: bool,
    pub allow_volume_expansion: bool,
    pub mount_options: Vec<String>,
    pub parameters: Vec<KeyValueEntry>,
    pub labels: Vec<KeyValueEntry>,
    pub annotations: Vec<KeyValueEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetadataFallbackFormValues {
    pub name: String,
    pub namespace: Option<String>,
    pub labels: Vec<KeyValueEntry>,
    pub annotations: Vec<KeyValueEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EnvSourceType {
    #[default]
    Literal,
    ConfigMapKey,
    SecretKey,
    FieldRef,
    ResourceFieldRef,
    ConfigMapEnvFrom,
    SecretEnvFrom,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ContainerEnvEntry {
    pub source_type: EnvSourceType,
    pub name: String,
    pub value: String,
    pub ref_name: String,
    pub ref_key: String,
    pub field_path: String,
    pub prefix: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerPortEntry {
    pub name: String,
    pub container_port: String,
    pub protocol: String,
}

impl Default for ContainerPortEntry {
    fn default() -> Self {
        Self {
            name: String::new(),
            container_port: String::new(),
            protocol: "TCP".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ContainerResourcesValues {
    pub cpu_request: String,
    pub memory_request: String,
    pub cpu_limit: String,
    pub memory_limit: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerFormValues {
    pub name: String,
    pub image: String,
    pub image_pull_policy: String,
    pub working_dir: String,
    pub command: Vec<String>,
    pub args: Vec<String>,
    pub resources: ContainerResourcesValues,
    pub environments: Vec<ContainerEnvEntry>,
    pub ports: Vec<ContainerPortEntry>,
}

impl Default for ContainerFormValues {
    fn default() -> Self {
        Self {
            name: String::new(),
            image: String::new(),
            image_pull_policy: "IfNotPresent".to_string(),
            working_dir: String::new(),
            command: Vec::new(),
            args: Vec::new(),
            resources: ContainerResourcesValues::default(),
            environments: Vec::new(),
            ports: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PodSpecFormValues {
    pub service_account_name: String,
    pub restart_policy: String,
    pub termination_grace_period_seconds: String,
    pub dns_policy: String,
    pub node_selector: Vec<KeyValueEntry>,
    pub host_network: bool,
    pub host_pid: bool,
    pub host_ipc: bool,
    pub containers: Vec<ContainerFormValues>,
}

impl Default for PodSpecFormValues {
    fn default() -> Self {
        Self {
            service_account_name: String::new(),
            restart_policy: "Always".to_string(),
            termination_grace_period_seconds: "30".to_string(),
            dns_policy: "ClusterFirst".to_string(),
            node_selector: Vec::new(),
            host_network: false,
            host_pid: false,
            host_ipc: false,
            containers: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeploymentFormValues {
    pub replicas: String,
    pub paused: bool,
    pub strategy_type: String,
    pub max_surge: String,
    pub max_unavailable: String,
    pub min_ready_seconds: String,
    pub revision_history_limit: String,
    pub progress_deadline_seconds: String,
    pub selector_labels: Vec<KeyValueEntry>,
    pub labels: Vec<KeyValueEntry>,
    pub annotations: Vec<KeyValueEntry>,
    pub pod_labels: Vec<KeyValueEntry>,
    pub pod_annotations: Vec<KeyValueEntry>,
    pub pod_spec: PodSpecFormValues,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatefulSetFormValues {
    pub replicas: String,
    pub service_name: String,
    pub pod_management_policy: String,
    pub strategy_type: String,
    pub partition: String,
    pub max_unavailable: String,
    pub min_ready_seconds: String,
    pub revision_history_limit: String,
    pub selector_labels: Vec<KeyValueEntry>,
    pub labels: Vec<KeyValueEntry>,
    pub annotations: Vec<KeyValueEntry>,
    pub pod_labels: Vec<KeyValueEntry>,
    pub pod_annotations: Vec<KeyValueEntry>,
    pub pod_spec: PodSpecFormValues,
    pub volume_claim_summaries: Vec<String>,
    pub pvc_retention_when_deleted: String,
    pub pvc_retention_when_scaled: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DaemonSetFormValues {
    pub strategy_type: String,
    pub max_unavailable: String,
    pub max_surge: String,
    pub min_ready_seconds: String,
    pub revision_history_limit: String,
    pub selector_labels: Vec<KeyValueEntry>,
    pub labels: Vec<KeyValueEntry>,
    pub annotations: Vec<KeyValueEntry>,
    pub pod_labels: Vec<KeyValueEntry>,
    pub pod_annotations: Vec<KeyValueEntry>,
    pub pod_spec: PodSpecFormValues,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplicaSetFormValues {
    pub replicas: String,
    pub min_ready_seconds: String,
    pub selector_labels: Vec<KeyValueEntry>,
    pub labels: Vec<KeyValueEntry>,
    pub annotations: Vec<KeyValueEntry>,
    pub pod_labels: Vec<KeyValueEntry>,
    pub pod_annotations: Vec<KeyValueEntry>,
    pub pod_spec: PodSpecFormValues,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobFormValues {
    pub completions: String,
    pub parallelism: String,
    pub backoff_limit: String,
    pub active_deadline_seconds: String,
    pub ttl_seconds_after_finished: String,
    pub suspend: bool,
    pub completion_mode: String,
    pub backoff_limit_per_index: String,
    pub max_failed_indexes: String,
    pub pod_replacement_policy: String,
    pub selector_labels: Vec<KeyValueEntry>,
    pub labels: Vec<KeyValueEntry>,
    pub annotations: Vec<KeyValueEntry>,
    pub pod_labels: Vec<KeyValueEntry>,
    pub pod_annotations: Vec<KeyValueEntry>,
    pub pod_spec: PodSpecFormValues,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CronJobFormValues {
    pub schedule: String,
    pub concurrency_policy: String,
    pub suspend: bool,
    pub starting_deadline_seconds: String,
    pub successful_jobs_history_limit: String,
    pub failed_jobs_history_limit: String,
    pub completions: String,
    pub parallelism: String,
    pub backoff_limit: String,
    pub active_deadline_seconds: String,
    pub ttl_seconds_after_finished: String,
    pub labels: Vec<KeyValueEntry>,
    pub annotations: Vec<KeyValueEntry>,
    pub pod_labels: Vec<KeyValueEntry>,
    pub pod_annotations: Vec<KeyValueEntry>,
    pub pod_spec: PodSpecFormValues,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PodFormValues {
    pub labels: Vec<KeyValueEntry>,
    pub annotations: Vec<KeyValueEntry>,
    pub pod_spec: PodSpecFormValues,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditFormModel {
    ConfigMap(ConfigMapFormValues),
    Secret(SecretFormValues),
    Namespace(NamespaceFormValues),
    PersistentVolume(PvFormValues),
    PersistentVolumeClaim(PvcFormValues),
    StorageClass(StorageClassFormValues),
    Deployment(DeploymentFormValues),
    StatefulSet(StatefulSetFormValues),
    DaemonSet(DaemonSetFormValues),
    ReplicaSet(ReplicaSetFormValues),
    Job(JobFormValues),
    CronJob(CronJobFormValues),
    Pod(PodFormValues),
    Service(ServiceFormValues),
    Ingress(IngressFormValues),
    Node(NodeFormValues),
    HorizontalPodAutoscaler(HpaFormValues),
    NetworkPolicy(NetworkPolicyFormValues),
    ResourceQuota(ResourceQuotaFormValues),
    LimitRange(LimitRangeFormValues),
    AdmissionWebhook(WebhookConfigFormValues),
    MetadataFallback(MetadataFallbackFormValues),
}

#[derive(Debug, Clone, PartialEq)]
pub struct EditModeTransition {
    pub mode: EditMode,
    pub raw_data: Value,
    pub yaml_content: String,
    pub form_model: Option<EditFormModel>,
}
