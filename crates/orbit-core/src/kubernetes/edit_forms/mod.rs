
use crate::kubernetes::raw::{format_raw_resource_yaml, parse_resource_yaml};

mod admission_webhook;
mod hpa;
mod network;
mod network_policy;
mod node;
mod quota;
mod templates;

pub use admission_webhook::{
    WebhookClientConfigMode, WebhookConfigFormValues, WebhookEntry, WebhookRuleEntry,
};
pub use hpa::{HpaFormValues, HpaMetricEntry, HpaMetricTargetType};
pub use network::{
    IngressFormValues, IngressPathEntry, IngressRuleGroupEntry, IngressTlsEntry, ServiceFormValues,
    ServicePortEntry,
};
pub use network_policy::{
    NetworkPolicyFormValues, NetworkPolicyPeerEntry, NetworkPolicyPortEntry,
    NetworkPolicyRuleEntry, is_valid_cidr, is_valid_np_port,
};
pub use node::{NodeFormValues, NodeTaintEntry};
pub use quota::{
    LIMIT_RANGE_TYPES, LimitRangeFormValues, LimitRangeItemEntry, RESOURCE_QUOTA_SCOPES,
    ResourceQuotaFormValues, is_valid_k8s_quantity,
};
pub use templates::default_resource_manifest;

const STORAGE_CLASS_DEFAULT_ANNOTATION: &str = "storageclass.kubernetes.io/is-default-class";
const STORAGE_CLASS_BETA_DEFAULT_ANNOTATION: &str =
    "storageclass.beta.kubernetes.io/is-default-class";

const GENERATED_METADATA_FIELDS: &[&str] = &[
    "uid",
    "resourceVersion",
    "generation",
    "creationTimestamp",
    "deletionTimestamp",
    "deletionGracePeriodSeconds",
    "selfLink",
    "managedFields",
    "ownerReferences",
];

const PRESERVED_SERVER_METADATA_FIELDS: &[&str] = &[
    "uid",
    "resourceVersion",
    "generation",
    "creationTimestamp",
    "ownerReferences",
];

mod apply;
mod extract;
mod pod_spec;
mod secrets_kv;
mod types;
mod validate;
mod validation;
mod yaml;

pub use apply::*;
pub use extract::*;
pub use pod_spec::*;
pub use secrets_kv::*;
pub use types::*;
pub use validate::*;
pub use validation::*;
pub use yaml::*;

#[cfg(test)]
#[path = "../../tests/edit_forms.rs"]
mod tests;
