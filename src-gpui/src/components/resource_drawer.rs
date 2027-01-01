use std::collections::BTreeSet;
use std::rc::Rc;

use gpui::{
    AnyElement, App, CursorStyle, FontWeight, MouseButton, SharedString, Styled,
    UniformListScrollHandle, Window, div, prelude::*, px,
};
use orbit_core::helm::HelmReleaseDetail;
use orbit_core::kubernetes::crds::DynamicResourceSpec;
use orbit_core::kubernetes::diagnostics::{RelatedResourceRef, ResourceContextSnapshot};
use orbit_core::kubernetes::models::EventInfo;
use orbit_core::kubernetes::rollouts::RolloutHistorySnapshot;
use orbit_ui::{Button, ButtonSize, ButtonVariant, TabItem, TabVariant, Tabs};

use crate::components::resource_kind::render_resource_kind_badge;
use crate::components::status_badge::{StatusBadgeVariant, render_status_badge_from_str};
use crate::components::yaml_viewer::YamlLoadStatus;
use crate::state::ClusterBridgeCommand;
use crate::theme::{OrbitTheme, apply_text_step};

pub const DEFAULT_DRAWER_WIDTH: f32 = 600.0;
pub const MIN_DRAWER_WIDTH: f32 = 380.0;
pub const MAX_DRAWER_WIDTH: f32 = 960.0;
pub const DRAWER_MIN_WORKSPACE_MARGIN: f32 = 240.0;
pub const MAX_DRAWER_HISTORY: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ResourceDrawerTabId {
    Overview,
    RolloutHistory,
    Events,
    Yaml,
    Custom(SharedString),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RolloutHistoryLoadStatus {
    #[default]
    Idle,
    Loading,
    Loaded,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DrawerEventsLoadStatus {
    #[default]
    Idle,
    Loading,
    Loaded,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DrawerContextLoadStatus {
    #[default]
    Idle,
    Loading,
    Loaded,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceDrawerTabDef {
    pub id: ResourceDrawerTabId,
    pub label: SharedString,
    pub badge: Option<SharedString>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResourceDrawerTarget {
    Deployment {
        name: String,
        namespace: String,
    },
    StatefulSet {
        name: String,
        namespace: String,
    },
    DaemonSet {
        name: String,
        namespace: String,
    },
    ReplicaSet {
        name: String,
        namespace: String,
    },
    Job {
        name: String,
        namespace: String,
    },
    CronJob {
        name: String,
        namespace: String,
    },
    Pod {
        name: String,
        namespace: String,
    },
    Service {
        name: String,
        namespace: String,
    },
    Ingress {
        name: String,
        namespace: String,
    },
    ConfigMap {
        name: String,
        namespace: String,
    },
    Secret {
        name: String,
        namespace: String,
    },
    PersistentVolume {
        name: String,
    },
    PersistentVolumeClaim {
        name: String,
        namespace: String,
    },
    NetworkPolicy {
        name: String,
        namespace: String,
    },
    PodSecurity {
        name: String,
        namespace: String,
    },
    ResourceQuota {
        name: String,
        namespace: String,
    },
    LimitRange {
        name: String,
        namespace: String,
    },
    Hpa {
        name: String,
        namespace: String,
    },
    StorageClass {
        name: String,
    },
    AdmissionWebhook {
        is_mutating: bool,
        name: String,
    },
    ServiceAccount {
        name: String,
        namespace: String,
    },
    Role {
        name: String,
        namespace: String,
    },
    RoleBinding {
        name: String,
        namespace: String,
    },
    ClusterRole {
        name: String,
    },
    ClusterRoleBinding {
        name: String,
    },
    SecurityPolicy {
        kind: String,
        name: String,
        namespace: String,
    },
    Node {
        name: String,
    },
    Namespace {
        name: String,
    },
    Event {
        uid: String,
        name: String,
        reason: String,
        namespace: String,
    },
    CustomResourceDefinition {
        name: String,
    },
    CustomResource {
        spec: DynamicResourceSpec,
        name: String,
        namespace: Option<String>,
    },
    HelmRelease {
        name: String,
        namespace: String,
    },
}

impl ResourceDrawerTarget {
    pub fn kind(&self) -> &str {
        match self {
            Self::Deployment { .. } => "Deployment",
            Self::StatefulSet { .. } => "StatefulSet",
            Self::DaemonSet { .. } => "DaemonSet",
            Self::ReplicaSet { .. } => "ReplicaSet",
            Self::Job { .. } => "Job",
            Self::CronJob { .. } => "CronJob",
            Self::Pod { .. } => "Pod",
            Self::Service { .. } => "Service",
            Self::Ingress { .. } => "Ingress",
            Self::ConfigMap { .. } => "ConfigMap",
            Self::Secret { .. } => "Secret",
            Self::PersistentVolume { .. } => "PersistentVolume",
            Self::PersistentVolumeClaim { .. } => "PersistentVolumeClaim",
            Self::NetworkPolicy { .. } => "NetworkPolicy",
            Self::PodSecurity { .. } => "Namespace",
            Self::ResourceQuota { .. } => "ResourceQuota",
            Self::LimitRange { .. } => "LimitRange",
            Self::Hpa { .. } => "HorizontalPodAutoscaler",
            Self::StorageClass { .. } => "StorageClass",
            Self::AdmissionWebhook {
                is_mutating: true, ..
            } => "MutatingWebhookConfiguration",
            Self::AdmissionWebhook {
                is_mutating: false, ..
            } => "ValidatingWebhookConfiguration",
            Self::ServiceAccount { .. } => "ServiceAccount",
            Self::Role { .. } => "Role",
            Self::RoleBinding { .. } => "RoleBinding",
            Self::ClusterRole { .. } => "ClusterRole",
            Self::ClusterRoleBinding { .. } => "ClusterRoleBinding",
            Self::SecurityPolicy { kind, .. } => match kind.as_str() {
                "NetworkPolicy" => "NetworkPolicy",
                "ResourceQuota" => "ResourceQuota",
                "LimitRange" => "LimitRange",
                "Namespace" => "Namespace",
                "ValidatingWebhookConfiguration" => "ValidatingWebhookConfiguration",
                "MutatingWebhookConfiguration" => "MutatingWebhookConfiguration",
                _ => "Policy",
            },
            Self::Node { .. } => "Node",
            Self::Namespace { .. } => "Namespace",
            Self::Event { .. } => "Event",
            Self::CustomResourceDefinition { .. } => "CustomResourceDefinition",
            Self::CustomResource { spec, .. } => spec.kind.as_str(),
            Self::HelmRelease { .. } => "HelmRelease",
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Deployment { name, .. }
            | Self::StatefulSet { name, .. }
            | Self::DaemonSet { name, .. }
            | Self::ReplicaSet { name, .. }
            | Self::Job { name, .. }
            | Self::CronJob { name, .. }
            | Self::Pod { name, .. }
            | Self::Service { name, .. }
            | Self::Ingress { name, .. }
            | Self::ConfigMap { name, .. }
            | Self::Secret { name, .. }
            | Self::PersistentVolume { name }
            | Self::PersistentVolumeClaim { name, .. }
            | Self::NetworkPolicy { name, .. }
            | Self::ResourceQuota { name, .. }
            | Self::LimitRange { name, .. }
            | Self::Hpa { name, .. }
            | Self::StorageClass { name }
            | Self::AdmissionWebhook { name, .. }
            | Self::ServiceAccount { name, .. }
            | Self::Role { name, .. }
            | Self::RoleBinding { name, .. }
            | Self::ClusterRole { name }
            | Self::ClusterRoleBinding { name }
            | Self::Node { name }
            | Self::Namespace { name }
            | Self::CustomResourceDefinition { name }
            | Self::CustomResource { name, .. }
            | Self::HelmRelease { name, .. } => name.as_str(),
            Self::SecurityPolicy {
                kind,
                name,
                namespace,
            } => {
                if kind.eq_ignore_ascii_case("Namespace") {
                    namespace.as_str()
                } else {
                    name.as_str()
                }
            }
            Self::PodSecurity { namespace, .. } => namespace.as_str(),
            Self::Event { name, uid, .. } => {
                if name.is_empty() {
                    uid.as_str()
                } else {
                    name.as_str()
                }
            }
        }
    }

    pub fn matches_deleted_resource(&self, kind: &str, namespace: &str, name: &str) -> bool {
        if self.kind() != kind {
            return false;
        }
        let target_ns = self.namespace().unwrap_or_default();
        if target_ns != namespace {
            return false;
        }
        match self {
            Self::Event {
                name: event_name,
                uid,
                ..
            } => event_name == name || uid == name,
            _ => self.name() == name,
        }
    }

    pub fn display_title(&self) -> &str {
        match self {
            Self::Deployment { name, .. }
            | Self::StatefulSet { name, .. }
            | Self::DaemonSet { name, .. }
            | Self::ReplicaSet { name, .. }
            | Self::Job { name, .. }
            | Self::CronJob { name, .. }
            | Self::Pod { name, .. }
            | Self::Service { name, .. }
            | Self::Ingress { name, .. }
            | Self::ConfigMap { name, .. }
            | Self::Secret { name, .. }
            | Self::PersistentVolume { name }
            | Self::PersistentVolumeClaim { name, .. }
            | Self::NetworkPolicy { name, .. }
            | Self::PodSecurity { name, .. }
            | Self::ResourceQuota { name, .. }
            | Self::LimitRange { name, .. }
            | Self::Hpa { name, .. }
            | Self::StorageClass { name }
            | Self::AdmissionWebhook { name, .. }
            | Self::ServiceAccount { name, .. }
            | Self::Role { name, .. }
            | Self::RoleBinding { name, .. }
            | Self::ClusterRole { name }
            | Self::ClusterRoleBinding { name }
            | Self::SecurityPolicy { name, .. }
            | Self::Node { name }
            | Self::Namespace { name }
            | Self::CustomResourceDefinition { name }
            | Self::CustomResource { name, .. }
            | Self::HelmRelease { name, .. } => name.as_str(),
            Self::Event { reason, .. } => reason.as_str(),
        }
    }

    pub fn namespace(&self) -> Option<&str> {
        match self {
            Self::Deployment { namespace, .. }
            | Self::StatefulSet { namespace, .. }
            | Self::DaemonSet { namespace, .. }
            | Self::ReplicaSet { namespace, .. }
            | Self::Job { namespace, .. }
            | Self::CronJob { namespace, .. }
            | Self::Pod { namespace, .. }
            | Self::Service { namespace, .. }
            | Self::Ingress { namespace, .. }
            | Self::ConfigMap { namespace, .. }
            | Self::Secret { namespace, .. }
            | Self::PersistentVolumeClaim { namespace, .. }
            | Self::NetworkPolicy { namespace, .. }
            | Self::ResourceQuota { namespace, .. }
            | Self::LimitRange { namespace, .. }
            | Self::Hpa { namespace, .. }
            | Self::ServiceAccount { namespace, .. }
            | Self::Role { namespace, .. }
            | Self::RoleBinding { namespace, .. }
            | Self::Event { namespace, .. }
            | Self::HelmRelease { namespace, .. } => Some(namespace.as_str()),
            Self::SecurityPolicy {
                kind, namespace, ..
            } => {
                if kind.eq_ignore_ascii_case("Namespace")
                    || namespace.is_empty()
                    || namespace == "-"
                {
                    None
                } else {
                    Some(namespace.as_str())
                }
            }
            Self::PersistentVolume { .. }
            | Self::StorageClass { .. }
            | Self::AdmissionWebhook { .. }
            | Self::ClusterRole { .. }
            | Self::ClusterRoleBinding { .. }
            | Self::PodSecurity { .. }
            | Self::Node { .. }
            | Self::Namespace { .. }
            | Self::CustomResourceDefinition { .. } => None,
            Self::CustomResource { namespace, .. } => namespace.as_deref(),
        }
    }

    pub fn supports_live_yaml(&self) -> bool {
        !matches!(self, Self::Event { .. } | Self::HelmRelease { .. })
    }

    pub fn supports_rollout_history(&self) -> bool {
        matches!(
            self,
            Self::Deployment { .. } | Self::StatefulSet { .. } | Self::DaemonSet { .. }
        )
    }

    pub fn events_query_scope(&self) -> Option<(Option<String>, Option<String>)> {
        match self {
            Self::Deployment { namespace, .. }
            | Self::StatefulSet { namespace, .. }
            | Self::DaemonSet { namespace, .. }
            | Self::ReplicaSet { namespace, .. }
            | Self::Job { namespace, .. }
            | Self::CronJob { namespace, .. }
            | Self::Pod { namespace, .. }
            | Self::Service { namespace, .. }
            | Self::Ingress { namespace, .. }
            | Self::ConfigMap { namespace, .. }
            | Self::Secret { namespace, .. }
            | Self::PersistentVolumeClaim { namespace, .. }
            | Self::NetworkPolicy { namespace, .. }
            | Self::PodSecurity { namespace, .. }
            | Self::ResourceQuota { namespace, .. }
            | Self::LimitRange { namespace, .. }
            | Self::Hpa { namespace, .. }
            | Self::ServiceAccount { namespace, .. }
            | Self::Role { namespace, .. }
            | Self::RoleBinding { namespace, .. } => {
                (!namespace.is_empty()).then(|| (Some(namespace.clone()), None))
            }
            Self::SecurityPolicy {
                name, namespace, ..
            } => {
                if !namespace.is_empty() && namespace != "-" {
                    Some((Some(namespace.clone()), None))
                } else {
                    Some((None, Some(name.clone())))
                }
            }
            Self::Node { name }
            | Self::PersistentVolume { name }
            | Self::StorageClass { name }
            | Self::AdmissionWebhook { name, .. }
            | Self::ClusterRole { name }
            | Self::ClusterRoleBinding { name } => Some((None, Some(name.clone()))),
            Self::Event { .. }
            | Self::Namespace { .. }
            | Self::CustomResourceDefinition { .. }
            | Self::CustomResource { .. }
            | Self::HelmRelease { .. } => None,
        }
    }

    pub fn supports_events(&self) -> bool {
        self.events_query_scope().is_some()
    }

    pub fn context_query_scope(&self) -> Option<(&'static str, String, String)> {
        match self {
            Self::Pod { name, namespace } => Some(("Pod", namespace.clone(), name.clone())),
            Self::Deployment { name, namespace } => {
                Some(("Deployment", namespace.clone(), name.clone()))
            }
            Self::ReplicaSet { name, namespace } => {
                Some(("ReplicaSet", namespace.clone(), name.clone()))
            }
            Self::StatefulSet { name, namespace } => {
                Some(("StatefulSet", namespace.clone(), name.clone()))
            }
            Self::DaemonSet { name, namespace } => {
                Some(("DaemonSet", namespace.clone(), name.clone()))
            }
            Self::Job { name, namespace } => Some(("Job", namespace.clone(), name.clone())),
            Self::CronJob { name, namespace } => Some(("CronJob", namespace.clone(), name.clone())),
            Self::Service { name, namespace } => Some(("Service", namespace.clone(), name.clone())),
            Self::Ingress { name, namespace } => Some(("Ingress", namespace.clone(), name.clone())),
            Self::ConfigMap { name, namespace } => {
                Some(("ConfigMap", namespace.clone(), name.clone()))
            }
            Self::Secret { name, namespace } => Some(("Secret", namespace.clone(), name.clone())),
            Self::PersistentVolumeClaim { name, namespace } => {
                Some(("PersistentVolumeClaim", namespace.clone(), name.clone()))
            }
            _ => None,
        }
    }

    pub fn supports_resource_context(&self) -> bool {
        self.context_query_scope().is_some()
    }

    pub fn short_label(&self) -> String {
        let name = self.name();
        if name.is_empty() {
            return String::new();
        }
        format_back_button_label(self.kind(), name)
    }
}

pub fn format_back_button_label(kind: &str, name: &str) -> String {
    const MAX_NAME_CHARS: usize = 24;
    let display_name = if name.chars().count() > MAX_NAME_CHARS {
        let prefix: String = name.chars().take(MAX_NAME_CHARS - 1).collect();
        format!("{prefix}…")
    } else {
        name.to_string()
    };
    format!("Back: {kind}/{display_name}")
}

pub fn resource_drawer_target_for_related_ref(
    rel: &RelatedResourceRef,
) -> Option<ResourceDrawerTarget> {
    let name = rel.name.trim();
    let namespace = rel.namespace.as_deref().map(str::trim).unwrap_or("");
    if name.is_empty() || namespace.is_empty() {
        return None;
    }
    let name = name.to_string();
    let namespace = namespace.to_string();
    match rel.kind.as_str() {
        "Pod" => Some(ResourceDrawerTarget::Pod { name, namespace }),
        "Deployment" => Some(ResourceDrawerTarget::Deployment { name, namespace }),
        "ReplicaSet" => Some(ResourceDrawerTarget::ReplicaSet { name, namespace }),
        "StatefulSet" => Some(ResourceDrawerTarget::StatefulSet { name, namespace }),
        "DaemonSet" => Some(ResourceDrawerTarget::DaemonSet { name, namespace }),
        "Job" => Some(ResourceDrawerTarget::Job { name, namespace }),
        "CronJob" => Some(ResourceDrawerTarget::CronJob { name, namespace }),
        "Service" => Some(ResourceDrawerTarget::Service { name, namespace }),
        "Ingress" => Some(ResourceDrawerTarget::Ingress { name, namespace }),
        "ConfigMap" => Some(ResourceDrawerTarget::ConfigMap { name, namespace }),
        "Secret" => Some(ResourceDrawerTarget::Secret { name, namespace }),
        "PersistentVolumeClaim" => {
            Some(ResourceDrawerTarget::PersistentVolumeClaim { name, namespace })
        }
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HelmDetailLoadStatus {
    #[default]
    Idle,
    Loading,
    Loaded,
    Forbidden,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HelmValuesMode {
    #[default]
    UserSupplied,
    Computed,
}

#[derive(Debug, Clone)]
pub struct ResourceDrawerState {
    pub is_open: bool,
    pub target: Option<ResourceDrawerTarget>,
    pub active_tab: ResourceDrawerTabId,
    pub width: f32,
    pub is_resizing: bool,
    pub yaml_cluster_id: Option<String>,
    pub yaml_generation: u64,
    pub yaml_status: YamlLoadStatus,
    pub yaml_content: Option<String>,
    pub yaml_scroll_handle: UniformListScrollHandle,
    pub yaml_error: Option<String>,
    pub rollout_cluster_id: Option<String>,
    pub rollout_generation: u64,
    pub rollout_status: RolloutHistoryLoadStatus,
    pub rollout_snapshot: Option<RolloutHistorySnapshot>,
    pub rollout_error: Option<String>,
    pub events_cluster_id: Option<String>,
    pub events_generation: u64,
    pub events_status: DrawerEventsLoadStatus,
    pub events: Vec<EventInfo>,
    pub events_error: Option<String>,
    pub context_cluster_id: Option<String>,
    pub context_generation: u64,
    pub context_status: DrawerContextLoadStatus,
    pub context_snapshot: Option<ResourceContextSnapshot>,
    pub context_error: Option<String>,
    pub history: Vec<ResourceDrawerTarget>,
    pub navigated_via_relationship: bool,
    pub revealed_secret_keys: BTreeSet<String>,
    pub helm_detail_cluster_id: Option<String>,
    pub helm_detail_generation: u64,
    pub helm_detail_status: HelmDetailLoadStatus,
    pub helm_detail: Option<HelmReleaseDetail>,
    pub helm_detail_error: Option<String>,
    pub helm_values_mode: HelmValuesMode,
    pub helm_requested_revision: Option<i64>,
}

impl Default for ResourceDrawerState {
    fn default() -> Self {
        Self {
            is_open: false,
            target: None,
            active_tab: ResourceDrawerTabId::Overview,
            width: DEFAULT_DRAWER_WIDTH,
            is_resizing: false,
            yaml_cluster_id: None,
            yaml_generation: 0,
            yaml_status: YamlLoadStatus::Idle,
            yaml_content: None,
            yaml_scroll_handle: UniformListScrollHandle::new(),
            yaml_error: None,
            rollout_cluster_id: None,
            rollout_generation: 0,
            rollout_status: RolloutHistoryLoadStatus::Idle,
            rollout_snapshot: None,
            rollout_error: None,
            events_cluster_id: None,
            events_generation: 0,
            events_status: DrawerEventsLoadStatus::Idle,
            events: Vec::new(),
            events_error: None,
            context_cluster_id: None,
            context_generation: 0,
            context_status: DrawerContextLoadStatus::Idle,
            context_snapshot: None,
            context_error: None,
            history: Vec::new(),
            navigated_via_relationship: false,
            revealed_secret_keys: BTreeSet::new(),
            helm_detail_cluster_id: None,
            helm_detail_generation: 0,
            helm_detail_status: HelmDetailLoadStatus::Idle,
            helm_detail: None,
            helm_detail_error: None,
            helm_values_mode: HelmValuesMode::UserSupplied,
            helm_requested_revision: None,
        }
    }
}

impl ResourceDrawerState {
    fn clear_yaml_cache(&mut self) {
        self.yaml_scroll_handle = UniformListScrollHandle::new();
    }

    pub fn open_or_switch(
        &mut self,
        cluster_id: Option<&str>,
        target: ResourceDrawerTarget,
        initial_tab: ResourceDrawerTabId,
    ) -> Option<ClusterBridgeCommand> {
        let same_target =
            self.target.as_ref() == Some(&target) && self.yaml_cluster_id.as_deref() == cluster_id;

        self.is_open = true;
        self.is_resizing = false;
        self.active_tab = initial_tab.clone();
        self.history.clear();
        self.navigated_via_relationship = false;

        if !same_target {
            self.target = Some(target);
            self.reset_loaded_target_state(cluster_id);
        }

        if matches!(self.target, Some(ResourceDrawerTarget::HelmRelease { .. })) {
            return self.ensure_helm_detail_loaded(cluster_id);
        }

        if initial_tab == ResourceDrawerTabId::Yaml {
            self.ensure_yaml_loaded(cluster_id)
        } else if initial_tab == ResourceDrawerTabId::RolloutHistory {
            self.ensure_rollout_history_loaded(cluster_id)
        } else if initial_tab == ResourceDrawerTabId::Events {
            self.ensure_events_loaded(cluster_id)
        } else {
            None
        }
    }

    pub fn select_tab(
        &mut self,
        cluster_id: Option<&str>,
        tab: ResourceDrawerTabId,
    ) -> Option<ClusterBridgeCommand> {
        self.active_tab = tab.clone();
        if tab == ResourceDrawerTabId::Yaml {
            self.ensure_yaml_loaded(cluster_id)
        } else if tab == ResourceDrawerTabId::RolloutHistory {
            self.ensure_rollout_history_loaded(cluster_id)
        } else if tab == ResourceDrawerTabId::Events {
            self.ensure_events_loaded(cluster_id)
        } else {
            None
        }
    }

    fn ensure_yaml_loaded(&mut self, cluster_id: Option<&str>) -> Option<ClusterBridgeCommand> {
        let target = self.target.as_ref()?;
        if !target.supports_live_yaml() {
            return None;
        }
        let same_cluster = self.yaml_cluster_id.as_deref() == cluster_id;
        if same_cluster
            && matches!(
                self.yaml_status,
                YamlLoadStatus::Loading | YamlLoadStatus::Loaded
            )
        {
            return None;
        }
        self.retry_yaml(cluster_id)
    }

    pub fn retry_yaml(&mut self, cluster_id: Option<&str>) -> Option<ClusterBridgeCommand> {
        let target = self.target.as_ref()?.clone();
        if !target.supports_live_yaml() {
            return None;
        }
        let Some(cid) = cluster_id.filter(|s| !s.trim().is_empty()) else {
            self.yaml_status = YamlLoadStatus::Error;
            self.yaml_content = None;
            self.clear_yaml_cache();
            self.yaml_error = Some("No active cluster connected.".to_string());
            return None;
        };

        self.yaml_cluster_id = Some(cid.to_string());
        self.yaml_generation = self.yaml_generation.saturating_add(1);
        self.yaml_status = YamlLoadStatus::Loading;
        self.yaml_content = None;
        self.clear_yaml_cache();
        self.yaml_error = None;

        Some(match &target {
            ResourceDrawerTarget::CustomResource {
                spec,
                name,
                namespace,
            } => ClusterBridgeCommand::LoadDynamicResourceYaml {
                cluster_id: cid.to_string(),
                generation: self.yaml_generation,
                spec: spec.clone(),
                namespace: namespace.clone(),
                name: name.clone(),
            },
            _ => ClusterBridgeCommand::LoadResourceYaml {
                cluster_id: cid.to_string(),
                generation: self.yaml_generation,
                kind: target.kind().to_string(),
                namespace: target.namespace().map(str::to_string),
                name: target.name().to_string(),
            },
        })
    }

    fn matches_yaml_response(
        &self,
        cluster_id: &str,
        generation: u64,
        kind: &str,
        namespace: Option<&str>,
        name: &str,
    ) -> bool {
        let Some(target) = self.target.as_ref() else {
            return false;
        };
        self.is_open
            && self.yaml_generation == generation
            && self.yaml_cluster_id.as_deref() == Some(cluster_id)
            && target.kind() == kind
            && target.namespace() == namespace
            && target.name() == name
    }

    pub fn apply_yaml_loaded(
        &mut self,
        cluster_id: &str,
        generation: u64,
        kind: &str,
        namespace: Option<&str>,
        name: &str,
        yaml: String,
    ) -> bool {
        if !self.matches_yaml_response(cluster_id, generation, kind, namespace, name) {
            return false;
        }
        self.yaml_scroll_handle = UniformListScrollHandle::new();
        self.yaml_status = YamlLoadStatus::Loaded;
        self.yaml_content = Some(yaml);
        self.yaml_error = None;
        true
    }

    pub fn apply_yaml_failed(
        &mut self,
        cluster_id: &str,
        generation: u64,
        kind: &str,
        namespace: Option<&str>,
        name: &str,
        message: String,
    ) -> bool {
        if !self.matches_yaml_response(cluster_id, generation, kind, namespace, name) {
            return false;
        }
        self.yaml_status = YamlLoadStatus::Error;
        self.yaml_content = None;
        self.clear_yaml_cache();
        self.yaml_error = Some(message);
        true
    }

    fn ensure_rollout_history_loaded(
        &mut self,
        cluster_id: Option<&str>,
    ) -> Option<ClusterBridgeCommand> {
        let target = self.target.as_ref()?;
        if !target.supports_rollout_history() {
            return None;
        }
        let same_cluster = self.rollout_cluster_id.as_deref() == cluster_id;
        if same_cluster
            && matches!(
                self.rollout_status,
                RolloutHistoryLoadStatus::Loading | RolloutHistoryLoadStatus::Loaded
            )
        {
            return None;
        }
        self.retry_rollout_history(cluster_id)
    }

    pub fn retry_rollout_history(
        &mut self,
        cluster_id: Option<&str>,
    ) -> Option<ClusterBridgeCommand> {
        let target = self.target.as_ref()?.clone();
        if !target.supports_rollout_history() {
            return None;
        }
        let Some(cid) = cluster_id.filter(|s| !s.trim().is_empty()) else {
            self.rollout_status = RolloutHistoryLoadStatus::Error;
            self.rollout_snapshot = None;
            self.rollout_error = Some("No active cluster connected.".to_string());
            return None;
        };
        let namespace = target.namespace()?;

        self.rollout_cluster_id = Some(cid.to_string());
        self.rollout_generation = self.rollout_generation.saturating_add(1);
        self.rollout_status = RolloutHistoryLoadStatus::Loading;
        self.rollout_error = None;

        Some(ClusterBridgeCommand::LoadRolloutHistory {
            cluster_id: cid.to_string(),
            generation: self.rollout_generation,
            kind: target.kind().to_string(),
            namespace: namespace.to_string(),
            name: target.name().to_string(),
        })
    }

    fn matches_rollout_response(
        &self,
        cluster_id: &str,
        generation: u64,
        kind: &str,
        namespace: &str,
        name: &str,
    ) -> bool {
        let Some(target) = self.target.as_ref() else {
            return false;
        };
        self.is_open
            && self.rollout_generation == generation
            && self.rollout_cluster_id.as_deref() == Some(cluster_id)
            && target.kind() == kind
            && target.namespace() == Some(namespace)
            && target.name() == name
    }

    pub fn apply_rollout_history_loaded(
        &mut self,
        cluster_id: &str,
        generation: u64,
        kind: &str,
        namespace: &str,
        name: &str,
        snapshot: RolloutHistorySnapshot,
    ) -> bool {
        if !self.matches_rollout_response(cluster_id, generation, kind, namespace, name) {
            return false;
        }
        self.rollout_status = RolloutHistoryLoadStatus::Loaded;
        self.rollout_snapshot = Some(snapshot);
        self.rollout_error = None;
        true
    }

    pub fn apply_rollout_history_failed(
        &mut self,
        cluster_id: &str,
        generation: u64,
        kind: &str,
        namespace: &str,
        name: &str,
        message: String,
    ) -> bool {
        if !self.matches_rollout_response(cluster_id, generation, kind, namespace, name) {
            return false;
        }
        self.rollout_status = RolloutHistoryLoadStatus::Error;
        self.rollout_error = Some(message);
        true
    }

    pub fn ensure_events_loaded(
        &mut self,
        cluster_id: Option<&str>,
    ) -> Option<ClusterBridgeCommand> {
        let target = self.target.as_ref()?;
        if !target.supports_events() {
            return None;
        }
        let same_cluster = self.events_cluster_id.as_deref() == cluster_id;
        if same_cluster
            && matches!(
                self.events_status,
                DrawerEventsLoadStatus::Loading | DrawerEventsLoadStatus::Loaded
            )
        {
            return None;
        }
        self.retry_events(cluster_id)
    }

    pub fn retry_events(&mut self, cluster_id: Option<&str>) -> Option<ClusterBridgeCommand> {
        let (namespace, object_name) = self.target.as_ref()?.events_query_scope()?;
        let Some(cid) = cluster_id.filter(|s| !s.trim().is_empty()) else {
            self.events_status = DrawerEventsLoadStatus::Error;
            self.events_error = Some("No active cluster connected.".to_string());
            return None;
        };

        self.events_cluster_id = Some(cid.to_string());
        self.events_generation = self.events_generation.saturating_add(1);
        self.events_status = DrawerEventsLoadStatus::Loading;
        self.events_error = None;

        Some(ClusterBridgeCommand::LoadResourceEvents {
            cluster_id: cid.to_string(),
            generation: self.events_generation,
            namespace,
            object_name,
        })
    }

    fn matches_events_response(&self, cluster_id: &str, generation: u64) -> bool {
        self.is_open
            && self.events_generation == generation
            && self.events_cluster_id.as_deref() == Some(cluster_id)
    }

    pub fn apply_events_loaded(
        &mut self,
        cluster_id: &str,
        generation: u64,
        events: Vec<EventInfo>,
    ) -> bool {
        if !self.matches_events_response(cluster_id, generation) {
            return false;
        }
        self.events_status = DrawerEventsLoadStatus::Loaded;
        self.events = events;
        self.events_error = None;
        true
    }

    pub fn apply_events_failed(
        &mut self,
        cluster_id: &str,
        generation: u64,
        message: String,
    ) -> bool {
        if !self.matches_events_response(cluster_id, generation) {
            return false;
        }
        self.events_status = DrawerEventsLoadStatus::Error;
        self.events_error = Some(message);
        true
    }

    fn reset_loaded_target_state(&mut self, cluster_id: Option<&str>) {
        self.yaml_cluster_id = cluster_id.map(str::to_string);
        self.yaml_generation = self.yaml_generation.saturating_add(1);
        self.yaml_status = YamlLoadStatus::Idle;
        self.yaml_content = None;
        self.clear_yaml_cache();
        self.yaml_error = None;
        self.rollout_cluster_id = cluster_id.map(str::to_string);
        self.rollout_generation = self.rollout_generation.saturating_add(1);
        self.rollout_status = RolloutHistoryLoadStatus::Idle;
        self.rollout_snapshot = None;
        self.rollout_error = None;
        self.events_cluster_id = cluster_id.map(str::to_string);
        self.events_generation = self.events_generation.saturating_add(1);
        self.events_status = DrawerEventsLoadStatus::Idle;
        self.events.clear();
        self.events_error = None;
        self.context_cluster_id = cluster_id.map(str::to_string);
        self.context_generation = self.context_generation.saturating_add(1);
        self.context_status = DrawerContextLoadStatus::Idle;
        self.context_snapshot = None;
        self.context_error = None;
        self.revealed_secret_keys.clear();
        self.helm_detail_cluster_id = cluster_id.map(str::to_string);
        self.helm_detail_generation = self.helm_detail_generation.saturating_add(1);
        self.helm_detail_status = HelmDetailLoadStatus::Idle;
        self.helm_detail = None;
        self.helm_detail_error = None;
        self.helm_values_mode = HelmValuesMode::UserSupplied;
        self.helm_requested_revision = None;
    }

    pub fn ensure_helm_detail_loaded(
        &mut self,
        cluster_id: Option<&str>,
    ) -> Option<ClusterBridgeCommand> {
        let same_cluster = self.helm_detail_cluster_id.as_deref() == cluster_id;
        if same_cluster
            && matches!(
                self.helm_detail_status,
                HelmDetailLoadStatus::Loading | HelmDetailLoadStatus::Loaded
            )
        {
            return None;
        }
        self.retry_helm_detail(cluster_id)
    }

    pub fn retry_helm_detail(
        &mut self,
        cluster_id: Option<&str>,
    ) -> Option<ClusterBridgeCommand> {
        let Some(ResourceDrawerTarget::HelmRelease { name, namespace }) = self.target.clone()
        else {
            return None;
        };
        let Some(cid) = cluster_id.filter(|s| !s.trim().is_empty()) else {
            self.helm_detail_status = HelmDetailLoadStatus::Error;
            self.helm_detail_error = Some("No active cluster connected.".to_string());
            return None;
        };
        self.helm_detail_cluster_id = Some(cid.to_string());
        self.helm_detail_generation = self.helm_detail_generation.saturating_add(1);
        self.helm_detail_status = HelmDetailLoadStatus::Loading;
        self.helm_detail_error = None;
        Some(ClusterBridgeCommand::LoadHelmReleaseDetail {
            cluster_id: cid.to_string(),
            generation: self.helm_detail_generation,
            namespace,
            name,
            revision: self.helm_requested_revision,
        })
    }

    pub fn select_helm_revision(
        &mut self,
        cluster_id: Option<&str>,
        revision: Option<i64>,
    ) -> Option<ClusterBridgeCommand> {
        self.helm_requested_revision = revision;
        self.retry_helm_detail(cluster_id)
    }

    pub fn set_helm_values_mode(&mut self, mode: HelmValuesMode) {
        self.helm_values_mode = mode;
    }

    pub fn apply_helm_detail_loaded(
        &mut self,
        cluster_id: &str,
        generation: u64,
        detail: HelmReleaseDetail,
    ) -> bool {
        if !self.is_open
            || self.helm_detail_generation != generation
            || self.helm_detail_cluster_id.as_deref() != Some(cluster_id)
        {
            return false;
        }
        let Some(ResourceDrawerTarget::HelmRelease { name, namespace }) = &self.target else {
            return false;
        };
        if name != &detail.name || namespace != &detail.namespace {
            return false;
        }
        self.helm_detail_status = HelmDetailLoadStatus::Loaded;
        self.helm_detail = Some(detail);
        self.helm_detail_error = None;
        true
    }

    pub fn apply_helm_detail_failed(
        &mut self,
        cluster_id: &str,
        generation: u64,
        namespace: &str,
        name: &str,
        forbidden: bool,
        message: String,
    ) -> bool {
        if !self.is_open
            || self.helm_detail_generation != generation
            || self.helm_detail_cluster_id.as_deref() != Some(cluster_id)
        {
            return false;
        }
        let Some(ResourceDrawerTarget::HelmRelease {
            name: target_name,
            namespace: target_ns,
        }) = &self.target
        else {
            return false;
        };
        if target_name != name || target_ns != namespace {
            return false;
        }
        self.helm_detail_status = if forbidden {
            HelmDetailLoadStatus::Forbidden
        } else {
            HelmDetailLoadStatus::Error
        };
        self.helm_detail_error = Some(message);
        true
    }

    pub fn ensure_context_loaded(
        &mut self,
        cluster_id: Option<&str>,
    ) -> Option<ClusterBridgeCommand> {
        let target = self.target.as_ref()?;
        if !target.supports_resource_context() {
            return None;
        }
        let same_cluster = self.context_cluster_id.as_deref() == cluster_id;
        if same_cluster
            && matches!(
                self.context_status,
                DrawerContextLoadStatus::Loading | DrawerContextLoadStatus::Loaded
            )
        {
            return None;
        }
        self.retry_context(cluster_id)
    }

    pub fn retry_context(&mut self, cluster_id: Option<&str>) -> Option<ClusterBridgeCommand> {
        let (kind, namespace, name) = self.target.as_ref()?.context_query_scope()?;
        let Some(cid) = cluster_id.filter(|s| !s.trim().is_empty()) else {
            self.context_status = DrawerContextLoadStatus::Error;
            self.context_error = Some("No active cluster connected.".to_string());
            return None;
        };

        self.context_cluster_id = Some(cid.to_string());
        self.context_generation = self.context_generation.saturating_add(1);
        self.context_status = DrawerContextLoadStatus::Loading;
        self.context_error = None;

        Some(ClusterBridgeCommand::LoadResourceContext {
            cluster_id: cid.to_string(),
            generation: self.context_generation,
            kind: kind.to_string(),
            namespace,
            name,
        })
    }

    fn matches_context_response(
        &self,
        cluster_id: &str,
        generation: u64,
        kind: &str,
        namespace: &str,
        name: &str,
    ) -> bool {
        if !self.is_open
            || self.context_generation != generation
            || self.context_cluster_id.as_deref() != Some(cluster_id)
        {
            return false;
        }
        self.target
            .as_ref()
            .and_then(ResourceDrawerTarget::context_query_scope)
            .is_some_and(|(tk, tns, tname)| tk == kind && tns == namespace && tname == name)
    }

    pub fn apply_context_loaded(
        &mut self,
        cluster_id: &str,
        generation: u64,
        kind: &str,
        namespace: &str,
        name: &str,
        snapshot: ResourceContextSnapshot,
    ) -> bool {
        if !self.matches_context_response(cluster_id, generation, kind, namespace, name) {
            return false;
        }
        self.context_status = DrawerContextLoadStatus::Loaded;
        self.context_snapshot = Some(snapshot);
        self.context_error = None;
        true
    }

    pub fn apply_context_failed(
        &mut self,
        cluster_id: &str,
        generation: u64,
        kind: &str,
        namespace: &str,
        name: &str,
        message: String,
    ) -> bool {
        if !self.matches_context_response(cluster_id, generation, kind, namespace, name) {
            return false;
        }
        self.context_status = DrawerContextLoadStatus::Error;
        self.context_error = Some(message);
        true
    }

    pub fn back_target(&self) -> Option<&ResourceDrawerTarget> {
        self.history.last()
    }

    pub fn back_button_label(&self) -> Option<String> {
        self.history.last().map(ResourceDrawerTarget::short_label)
    }

    pub fn navigate_to_related_target(
        &mut self,
        cluster_id: Option<&str>,
        target: ResourceDrawerTarget,
    ) -> Vec<ClusterBridgeCommand> {
        if self.target.as_ref() == Some(&target) {
            return Vec::new();
        }
        if let Some(prev) = self.target.take()
            && self.history.last() != Some(&prev)
        {
            if self.history.len() >= MAX_DRAWER_HISTORY {
                self.history.remove(0);
            }
            self.history.push(prev);
        }
        self.is_open = true;
        self.is_resizing = false;
        self.active_tab = ResourceDrawerTabId::Overview;
        self.target = Some(target);
        self.navigated_via_relationship = true;
        self.reset_loaded_target_state(cluster_id);

        let mut cmds = Vec::new();
        if let Some(cmd) = self.ensure_events_loaded(cluster_id) {
            cmds.push(cmd);
        }
        if let Some(cmd) = self.ensure_context_loaded(cluster_id) {
            cmds.push(cmd);
        }
        cmds
    }

    pub fn navigate_back(&mut self, cluster_id: Option<&str>) -> Vec<ClusterBridgeCommand> {
        let Some(prev) = self.history.pop() else {
            return Vec::new();
        };
        self.is_open = true;
        self.is_resizing = false;
        self.active_tab = ResourceDrawerTabId::Overview;
        self.target = Some(prev);
        self.navigated_via_relationship = !self.history.is_empty();
        self.reset_loaded_target_state(cluster_id);

        let mut cmds = Vec::new();
        if let Some(cmd) = self.ensure_events_loaded(cluster_id) {
            cmds.push(cmd);
        }
        if let Some(cmd) = self.ensure_context_loaded(cluster_id) {
            cmds.push(cmd);
        }
        cmds
    }

    pub fn is_secret_key_revealed(&self, key: &str) -> bool {
        self.revealed_secret_keys.contains(key)
    }

    pub fn toggle_secret_key_revealed(&mut self, key: &str) {
        if !self.revealed_secret_keys.remove(key) {
            self.revealed_secret_keys.insert(key.to_string());
        }
    }

    pub fn close(&mut self) {
        self.is_open = false;
        self.is_resizing = false;
        self.yaml_generation = self.yaml_generation.saturating_add(1);
        self.rollout_generation = self.rollout_generation.saturating_add(1);
        self.events_generation = self.events_generation.saturating_add(1);
        self.events_status = DrawerEventsLoadStatus::Idle;
        self.events.clear();
        self.events_error = None;
        self.context_generation = self.context_generation.saturating_add(1);
        self.context_status = DrawerContextLoadStatus::Idle;
        self.context_snapshot = None;
        self.context_error = None;
        self.history.clear();
        self.navigated_via_relationship = false;
        self.revealed_secret_keys.clear();
        self.helm_detail_generation = self.helm_detail_generation.saturating_add(1);
        self.helm_detail_status = HelmDetailLoadStatus::Idle;
        self.helm_detail = None;
        self.helm_detail_error = None;
        self.helm_requested_revision = None;
        self.helm_values_mode = HelmValuesMode::UserSupplied;
    }

    pub fn close_if_deleted(&mut self, kind: &str, namespace: &str, name: &str) -> bool {
        if !self.is_open {
            return false;
        }
        let matches = self
            .target
            .as_ref()
            .is_some_and(|target| target.matches_deleted_resource(kind, namespace, name));
        if matches {
            self.close();
        }
        matches
    }

    pub fn reset_for_context_change(&mut self) {
        self.is_open = false;
        self.is_resizing = false;
        self.target = None;
        self.reset_loaded_target_state(None);
        self.history.clear();
        self.navigated_via_relationship = false;
    }

    pub fn start_resize(&mut self) {
        self.is_resizing = true;
    }

    pub fn stop_resize(&mut self) {
        self.is_resizing = false;
    }

    pub fn update_resize_from_window_x(&mut self, window_width: f32, pointer_x: f32) -> bool {
        let desired = window_width - pointer_x;
        let clamped = clamp_drawer_width(desired);
        if (self.width - clamped).abs() <= f32::EPSILON {
            return false;
        }
        self.width = clamped;
        true
    }
}

pub fn clamp_drawer_width(width: f32) -> f32 {
    if !width.is_finite() {
        return DEFAULT_DRAWER_WIDTH;
    }
    width.clamp(MIN_DRAWER_WIDTH, MAX_DRAWER_WIDTH)
}

pub fn effective_drawer_width(requested_width: f32, window_width: f32) -> f32 {
    let clamped = clamp_drawer_width(requested_width);
    if !window_width.is_finite() || window_width <= 0.0 {
        return clamped;
    }
    let max_for_viewport = (window_width - DRAWER_MIN_WORKSPACE_MARGIN).max(200.0);
    clamped.min(max_for_viewport)
}

pub type DrawerActionCallback = Rc<dyn Fn(&mut Window, &mut App)>;
pub type DrawerTabSelectCallback = Rc<dyn Fn(ResourceDrawerTabId, &mut Window, &mut App)>;
pub type CopiedCallback = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;

pub struct ResourceDrawerProps {
    pub title: SharedString,
    pub kind: SharedString,
    pub namespace: Option<SharedString>,
    pub age: Option<SharedString>,
    pub status: Option<SharedString>,
    pub tabs: Vec<ResourceDrawerTabDef>,
    pub active_tab: ResourceDrawerTabId,
    pub width: f32,
    pub window_width: f32,
    pub on_select_tab: DrawerTabSelectCallback,
    pub on_close: DrawerActionCallback,
    pub on_start_resize: DrawerActionCallback,
    pub on_copied_title: Option<CopiedCallback>,
    pub back_label: Option<SharedString>,
    pub on_navigate_back: Option<DrawerActionCallback>,
    pub header_action: Option<AnyElement>,
    pub body: AnyElement,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DrawerOverlayStyle {
    pub panel_bg: gpui::Rgba,
    pub border_color: gpui::Rgba,
    pub shadows: Vec<gpui::BoxShadow>,
}

pub fn resolve_drawer_overlay_style(theme: &OrbitTheme) -> DrawerOverlayStyle {
    DrawerOverlayStyle {
        panel_bg: theme.surface.overlay_bg,
        border_color: theme.border.strong,
        shadows: theme.style.overlay_shadows.clone(),
    }
}

pub fn drawer_uses_drop_shadow(theme: &OrbitTheme) -> bool {
    !theme.style.overlay_shadows.is_empty()
}

pub fn render_resource_drawer(
    is_open: bool,
    props: Option<ResourceDrawerProps>,
    theme: &OrbitTheme,
) -> Option<AnyElement> {
    if !is_open {
        return None;
    }
    let props = props?;

    let mut meta_parts: Vec<SharedString> = Vec::new();
    if let Some(ns) = props.namespace.as_ref().filter(|s| !s.is_empty()) {
        meta_parts.push(SharedString::from(format!("Namespace: {ns}")));
    }
    if let Some(age) = props.age.as_ref().filter(|s| !s.is_empty()) {
        meta_parts.push(SharedString::from(format!("Age: {age}")));
    }

    let header = div()
        .w_full()
        .px_4()
        .pt_2()
        .pb_3()
        .border_b_1()
        .border_color(theme.border.default)
        .flex()
        .flex_col()
        .gap_2()
        .when_some(props.back_label.zip(props.on_navigate_back), |el, (label, on_back)| {
            el.child(
                div().flex().items_center().child(
                    Button::new("resource-drawer-back", label)
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Xs)
                        .leading(crate::icons::render_icon(
                            lucide_icons::Icon::ArrowLeft,
                            px(12.0),
                            theme.text.secondary,
                        ))
                        .on_click(move |_, window, cx| on_back(window, cx)),
                ),
            )
        })
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(render_resource_kind_badge(props.kind.as_ref(), theme))
                        .when_some(props.status.as_ref(), |el, status| {
                            el.child(render_status_badge_from_str(
                                status.as_ref(),
                                StatusBadgeVariant::Pill,
                                theme,
                            ))
                        }),
                )
                .when_some(props.header_action, |el, action| el.child(action)),
        )
        .child({
            let mut copy_title = orbit_ui::CopyButton::new("resource-drawer-copy-title")
                .value(props.title.clone())
                .icon(crate::icons::render_icon(
                    lucide_icons::Icon::Copy,
                    px(12.0),
                    theme.text.secondary,
                ))
                .tooltip("Copy resource name")
                .size(orbit_ui::ButtonSize::Xs);
            if let Some(cb) = props.on_copied_title {
                copy_title = copy_title.on_copied(move |copied, window, cx| cb(copied, window, cx));
            }
            div()
                .w_full()
                .min_w_0()
                .flex()
                .items_center()
                .gap_1p5()
                .child(
                    apply_text_step(div(), theme.typography.size_lg)
                        .min_w_0()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text.primary)
                        .truncate()
                        .child(props.title),
                )
                .child(div().flex_shrink_0().child(copy_title))
        })
        .when(!meta_parts.is_empty(), |el| {
            el.child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .children(meta_parts.into_iter().map(|part| {
                        apply_text_step(div(), theme.typography.size_xs)
                            .text_color(theme.text.muted)
                            .child(part)
                    })),
            )
        });

    let active_idx = props
        .tabs
        .iter()
        .position(|tab| tab.id == props.active_tab)
        .unwrap_or(0);
    let tab_ids: Vec<ResourceDrawerTabId> = props.tabs.iter().map(|t| t.id.clone()).collect();
    let on_select_tab = props.on_select_tab.clone();
    let mut stock_tabs = Tabs::new("resource-drawer-tabs")
        .variant(TabVariant::Underline)
        .active_id(SharedString::from(active_idx.to_string()))
        .on_select(move |id, window, cx| {
            if let Ok(ix) = id.parse::<usize>()
                && let Some(tab_id) = tab_ids.get(ix)
            {
                on_select_tab(tab_id.clone(), window, cx);
            }
        });
    for (ix, tab) in props.tabs.into_iter().enumerate() {
        let mut item = TabItem::new(SharedString::from(ix.to_string()), tab.label);
        if let Some(badge) = tab.badge {
            item = item.badge(badge);
        }
        stock_tabs = stock_tabs.item(item);
    }

    let tab_bar = div()
        .w_full()
        .px_3()
        .border_b_1()
        .border_color(theme.border.default)
        .child(stock_tabs);

    let on_start_resize = props.on_start_resize;
    let resize_handle = div()
        .id("resource-drawer-resize-handle")
        .absolute()
        .top_0()
        .bottom_0()
        .left(px(-3.0))
        .w(px(6.0))
        .cursor(CursorStyle::ResizeLeftRight)
        .hover(|s| s.bg(theme.accent.soft))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            on_start_resize(window, cx);
        });

    let container = div()
        .id("resource-drawer-shell")
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .min_h_0()
        .child(resize_handle)
        .child(header)
        .child(tab_bar)
        .child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .flex_col()
                .child(props.body),
        );

    Some(container.into_any_element())
}

pub fn resource_drawer_target_for_event(
    event: &orbit_core::kubernetes::models::EventInfo,
) -> Option<ResourceDrawerTarget> {
    let name = event.object_name.trim();
    if name.is_empty() {
        return None;
    }
    let ns = event.namespace.trim();
    let namespaced = || (!ns.is_empty()).then(|| (name.to_string(), ns.to_string()));

    match event.object_kind.as_str() {
        "Node" => Some(ResourceDrawerTarget::Node {
            name: name.to_string(),
        }),
        "PersistentVolume" => Some(ResourceDrawerTarget::PersistentVolume {
            name: name.to_string(),
        }),
        "Namespace" => Some(ResourceDrawerTarget::Namespace {
            name: name.to_string(),
        }),
        "StorageClass" => Some(ResourceDrawerTarget::StorageClass {
            name: name.to_string(),
        }),
        "Pod" => {
            namespaced().map(|(name, namespace)| ResourceDrawerTarget::Pod { name, namespace })
        }
        "Deployment" => namespaced()
            .map(|(name, namespace)| ResourceDrawerTarget::Deployment { name, namespace }),
        "StatefulSet" => namespaced()
            .map(|(name, namespace)| ResourceDrawerTarget::StatefulSet { name, namespace }),
        "DaemonSet" => namespaced()
            .map(|(name, namespace)| ResourceDrawerTarget::DaemonSet { name, namespace }),
        "ReplicaSet" => namespaced()
            .map(|(name, namespace)| ResourceDrawerTarget::ReplicaSet { name, namespace }),
        "Job" => {
            namespaced().map(|(name, namespace)| ResourceDrawerTarget::Job { name, namespace })
        }
        "CronJob" => {
            namespaced().map(|(name, namespace)| ResourceDrawerTarget::CronJob { name, namespace })
        }
        "Service" => {
            namespaced().map(|(name, namespace)| ResourceDrawerTarget::Service { name, namespace })
        }
        "Ingress" => {
            namespaced().map(|(name, namespace)| ResourceDrawerTarget::Ingress { name, namespace })
        }
        "ConfigMap" => namespaced()
            .map(|(name, namespace)| ResourceDrawerTarget::ConfigMap { name, namespace }),
        "Secret" => {
            namespaced().map(|(name, namespace)| ResourceDrawerTarget::Secret { name, namespace })
        }
        "PersistentVolumeClaim" => {
            namespaced().map(
                |(name, namespace)| ResourceDrawerTarget::PersistentVolumeClaim { name, namespace },
            )
        }
        "NetworkPolicy" => namespaced()
            .map(|(name, namespace)| ResourceDrawerTarget::NetworkPolicy { name, namespace }),
        "ServiceAccount" => namespaced()
            .map(|(name, namespace)| ResourceDrawerTarget::ServiceAccount { name, namespace }),
        "Role" => {
            namespaced().map(|(name, namespace)| ResourceDrawerTarget::Role { name, namespace })
        }
        "RoleBinding" => namespaced()
            .map(|(name, namespace)| ResourceDrawerTarget::RoleBinding { name, namespace }),
        "ClusterRole" => Some(ResourceDrawerTarget::ClusterRole {
            name: name.to_string(),
        }),
        "ClusterRoleBinding" => Some(ResourceDrawerTarget::ClusterRoleBinding {
            name: name.to_string(),
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resource_drawer_open_switch_and_close_transitions() {
        let mut state = ResourceDrawerState::default();
        let dep_a = ResourceDrawerTarget::Deployment {
            name: "api".to_string(),
            namespace: "default".to_string(),
        };
        let dep_b = ResourceDrawerTarget::Deployment {
            name: "web".to_string(),
            namespace: "prod".to_string(),
        };

        let cmd = state.open_or_switch(
            Some("cluster-1"),
            dep_a.clone(),
            ResourceDrawerTabId::Overview,
        );
        assert!(cmd.is_none());
        assert!(state.is_open);
        assert_eq!(state.active_tab, ResourceDrawerTabId::Overview);
        assert_eq!(state.yaml_status, YamlLoadStatus::Idle);

        let cmd = state.select_tab(Some("cluster-1"), ResourceDrawerTabId::Yaml);
        match cmd {
            Some(ClusterBridgeCommand::LoadResourceYaml {
                cluster_id,
                generation,
                kind,
                namespace,
                name,
            }) => {
                assert_eq!(cluster_id, "cluster-1");
                assert_eq!(generation, 2);
                assert_eq!(kind, "Deployment");
                assert_eq!(namespace.as_deref(), Some("default"));
                assert_eq!(name, "api");
            }
            other => panic!("expected LoadResourceYaml, got {other:?}"),
        }
        let gen_a = state.yaml_generation;
        assert!(state.apply_yaml_loaded(
            "cluster-1",
            gen_a,
            "Deployment",
            Some("default"),
            "api",
            "kind: Deployment".to_string(),
        ));
        assert_eq!(state.yaml_status, YamlLoadStatus::Loaded);

        let cmd_b = state.open_or_switch(
            Some("cluster-1"),
            dep_b.clone(),
            ResourceDrawerTabId::Overview,
        );
        assert!(cmd_b.is_none());
        assert!(state.is_open);
        assert_eq!(state.target, Some(dep_b));
        assert!(state.yaml_generation > gen_a);
        assert_eq!(state.yaml_status, YamlLoadStatus::Idle);
        assert!(state.yaml_content.is_none());

        state.width = 720.0;
        state.close();
        assert!(!state.is_open);
        assert_eq!(state.width, 720.0);
    }

    #[test]
    fn test_resource_drawer_rejects_stale_yaml_responses() {
        let mut state = ResourceDrawerState::default();
        let dep_a = ResourceDrawerTarget::Deployment {
            name: "api".to_string(),
            namespace: "default".to_string(),
        };
        let dep_b = ResourceDrawerTarget::Deployment {
            name: "web".to_string(),
            namespace: "default".to_string(),
        };

        let _ = state.open_or_switch(Some("c1"), dep_a, ResourceDrawerTabId::Yaml);
        let gen_a = state.yaml_generation;

        let _ = state.open_or_switch(Some("c1"), dep_b, ResourceDrawerTabId::Yaml);
        let gen_b = state.yaml_generation;
        assert!(gen_b > gen_a);

        let stale_applied = state.apply_yaml_loaded(
            "c1",
            gen_a,
            "Deployment",
            Some("default"),
            "api",
            "stale".to_string(),
        );
        assert!(!stale_applied);
        assert_ne!(state.yaml_content.as_deref(), Some("stale"));

        let fresh_applied = state.apply_yaml_loaded(
            "c1",
            gen_b,
            "Deployment",
            Some("default"),
            "web",
            "fresh-yaml".to_string(),
        );
        assert!(fresh_applied);
        assert_eq!(state.yaml_content.as_deref(), Some("fresh-yaml"));
    }

    #[test]
    fn test_resource_drawer_resize_and_responsive_viewport_clamping() {
        let mut state = ResourceDrawerState::default();
        state.update_resize_from_window_x(1200.0, 1000.0);
        assert_eq!(state.width, MIN_DRAWER_WIDTH);

        state.update_resize_from_window_x(1400.0, 100.0);
        assert_eq!(state.width, MAX_DRAWER_WIDTH);

        assert_eq!(effective_drawer_width(700.0, 800.0), 560.0);
        assert!(800.0 - effective_drawer_width(700.0, 800.0) >= DRAWER_MIN_WORKSPACE_MARGIN);
    }

    #[test]
    fn test_resource_drawer_event_target_skips_bridge_yaml_fetch() {
        let mut state = ResourceDrawerState::default();
        let event = ResourceDrawerTarget::Event {
            uid: "evt-1".to_string(),
            name: "pod.12345".to_string(),
            reason: "Scheduled".to_string(),
            namespace: "default".to_string(),
        };

        let cmd = state.open_or_switch(Some("c1"), event, ResourceDrawerTabId::Yaml);
        assert!(cmd.is_none());
        assert!(state.is_open);
    }

    #[test]
    fn test_pod_drawer_target_metadata_and_yaml_support() {
        let pod = ResourceDrawerTarget::Pod {
            name: "api-0".to_string(),
            namespace: "prod".to_string(),
        };
        assert_eq!(pod.kind(), "Pod");
        assert_eq!(pod.name(), "api-0");
        assert_eq!(pod.display_title(), "api-0");
        assert_eq!(pod.namespace(), Some("prod"));
        assert!(pod.supports_live_yaml());
    }

    #[test]
    fn test_service_drawer_target_metadata_and_yaml_support() {
        let svc = ResourceDrawerTarget::Service {
            name: "api-svc".to_string(),
            namespace: "prod".to_string(),
        };
        assert_eq!(svc.kind(), "Service");
        assert_eq!(svc.name(), "api-svc");
        assert_eq!(svc.display_title(), "api-svc");
        assert_eq!(svc.namespace(), Some("prod"));
        assert!(svc.supports_live_yaml());
    }

    #[test]
    fn test_resource_drawer_target_configmap_metadata_and_yaml_command() {
        let target = ResourceDrawerTarget::ConfigMap {
            name: "app-config".to_string(),
            namespace: "prod".to_string(),
        };
        assert_eq!(target.kind(), "ConfigMap");
        assert_eq!(target.name(), "app-config");
        assert_eq!(target.display_title(), "app-config");
        assert_eq!(target.namespace(), Some("prod"));
        assert!(target.supports_live_yaml());

        let mut state = ResourceDrawerState::default();
        let cmd = state.open_or_switch(Some("ctx-a"), target, ResourceDrawerTabId::Yaml);
        assert_eq!(
            cmd,
            Some(ClusterBridgeCommand::LoadResourceYaml {
                cluster_id: "ctx-a".to_string(),
                generation: 2,
                kind: "ConfigMap".to_string(),
                namespace: Some("prod".to_string()),
                name: "app-config".to_string(),
            })
        );
    }

    #[test]
    fn test_secret_drawer_target_and_revealed_keys_reset() {
        let target = ResourceDrawerTarget::Secret {
            name: "db-creds".to_string(),
            namespace: "prod".to_string(),
        };
        assert_eq!(target.kind(), "Secret");
        assert_eq!(target.name(), "db-creds");
        assert_eq!(target.display_title(), "db-creds");
        assert_eq!(target.namespace(), Some("prod"));
        assert!(target.supports_live_yaml());

        let mut state = ResourceDrawerState::default();
        let _ = state.open_or_switch(
            Some("ctx-a"),
            target.clone(),
            ResourceDrawerTabId::Custom(SharedString::from("data")),
        );
        assert!(!state.is_secret_key_revealed("password"));

        state.toggle_secret_key_revealed("password");
        assert!(state.is_secret_key_revealed("password"));

        // Switching to the same target keeps revealed keys
        let _ = state.open_or_switch(Some("ctx-a"), target, ResourceDrawerTabId::Overview);
        assert!(state.is_secret_key_revealed("password"));

        // Switching to a different target clears revealed keys
        let other = ResourceDrawerTarget::Secret {
            name: "api-token".to_string(),
            namespace: "prod".to_string(),
        };
        let _ = state.open_or_switch(
            Some("ctx-a"),
            other,
            ResourceDrawerTabId::Custom(SharedString::from("data")),
        );
        assert!(!state.is_secret_key_revealed("password"));

        state.toggle_secret_key_revealed("token");
        assert!(state.is_secret_key_revealed("token"));

        // Closing clears revealed keys
        state.close();
        assert!(!state.is_secret_key_revealed("token"));

        // Context change clears revealed keys
        state.toggle_secret_key_revealed("token");
        assert!(state.is_secret_key_revealed("token"));
        state.reset_for_context_change();
        assert!(!state.is_secret_key_revealed("token"));
    }

    #[test]
    fn test_statefulset_drawer_target_metadata_and_yaml_support() {
        let target = ResourceDrawerTarget::StatefulSet {
            name: "redis".to_string(),
            namespace: "cache".to_string(),
        };
        assert_eq!(target.kind(), "StatefulSet");
        assert_eq!(target.name(), "redis");
        assert_eq!(target.display_title(), "redis");
        assert_eq!(target.namespace(), Some("cache"));
        assert!(target.supports_live_yaml());
    }

    #[test]
    fn test_daemonset_drawer_target_metadata_and_yaml_support() {
        let target = ResourceDrawerTarget::DaemonSet {
            name: "fluent-bit".to_string(),
            namespace: "logging".to_string(),
        };
        assert_eq!(target.kind(), "DaemonSet");
        assert_eq!(target.name(), "fluent-bit");
        assert_eq!(target.display_title(), "fluent-bit");
        assert_eq!(target.namespace(), Some("logging"));
        assert!(target.supports_live_yaml());
    }

    #[test]
    fn test_replicaset_drawer_target_metadata_and_yaml_support() {
        let target = ResourceDrawerTarget::ReplicaSet {
            name: "web-rs".to_string(),
            namespace: "prod".to_string(),
        };
        assert_eq!(target.kind(), "ReplicaSet");
        assert_eq!(target.name(), "web-rs");
        assert_eq!(target.display_title(), "web-rs");
        assert_eq!(target.namespace(), Some("prod"));
        assert!(target.supports_live_yaml());
    }

    #[test]
    fn test_job_drawer_target_metadata_and_yaml_support() {
        let target = ResourceDrawerTarget::Job {
            name: "db-migrate".to_string(),
            namespace: "prod".to_string(),
        };
        assert_eq!(target.kind(), "Job");
        assert_eq!(target.name(), "db-migrate");
        assert_eq!(target.display_title(), "db-migrate");
        assert_eq!(target.namespace(), Some("prod"));
        assert!(target.supports_live_yaml());

        let mut state = ResourceDrawerState::default();
        let cmd = state.open_or_switch(Some("ctx-a"), target, ResourceDrawerTabId::Yaml);
        assert_eq!(
            cmd,
            Some(ClusterBridgeCommand::LoadResourceYaml {
                cluster_id: "ctx-a".to_string(),
                generation: 2,
                kind: "Job".to_string(),
                namespace: Some("prod".to_string()),
                name: "db-migrate".to_string(),
            })
        );
    }

    #[test]
    fn test_resource_drawer_target_cronjob_metadata_and_yaml_command() {
        let target = ResourceDrawerTarget::CronJob {
            name: "nightly-backup".to_string(),
            namespace: "prod".to_string(),
        };
        assert_eq!(target.kind(), "CronJob");
        assert_eq!(target.name(), "nightly-backup");
        assert_eq!(target.display_title(), "nightly-backup");
        assert_eq!(target.namespace(), Some("prod"));
        assert!(target.supports_live_yaml());

        let mut state = ResourceDrawerState::default();
        let cmd = state.open_or_switch(Some("ctx-a"), target, ResourceDrawerTabId::Yaml);
        assert_eq!(
            cmd,
            Some(ClusterBridgeCommand::LoadResourceYaml {
                cluster_id: "ctx-a".to_string(),
                generation: 2,
                kind: "CronJob".to_string(),
                namespace: Some("prod".to_string()),
                name: "nightly-backup".to_string(),
            })
        );
    }

    #[test]
    fn test_ingress_drawer_target_metadata_and_yaml_support() {
        let target = ResourceDrawerTarget::Ingress {
            name: "web-ingress".to_string(),
            namespace: "prod".to_string(),
        };
        assert_eq!(target.kind(), "Ingress");
        assert_eq!(target.name(), "web-ingress");
        assert_eq!(target.display_title(), "web-ingress");
        assert_eq!(target.namespace(), Some("prod"));
        assert!(target.supports_live_yaml());

        let mut state = ResourceDrawerState::default();
        let cmd = state.open_or_switch(Some("ctx-a"), target, ResourceDrawerTabId::Yaml);
        assert_eq!(
            cmd,
            Some(ClusterBridgeCommand::LoadResourceYaml {
                cluster_id: "ctx-a".to_string(),
                generation: 2,
                kind: "Ingress".to_string(),
                namespace: Some("prod".to_string()),
                name: "web-ingress".to_string(),
            })
        );
    }

    #[test]
    fn test_persistent_volume_drawer_target_metadata_and_yaml_support() {
        let target = ResourceDrawerTarget::PersistentVolume {
            name: "pv-data-01".to_string(),
        };
        assert_eq!(target.kind(), "PersistentVolume");
        assert_eq!(target.name(), "pv-data-01");
        assert_eq!(target.display_title(), "pv-data-01");
        assert_eq!(target.namespace(), None);
        assert!(target.supports_live_yaml());

        let mut state = ResourceDrawerState::default();
        let cmd = state.open_or_switch(Some("ctx-a"), target, ResourceDrawerTabId::Yaml);
        assert_eq!(
            cmd,
            Some(ClusterBridgeCommand::LoadResourceYaml {
                cluster_id: "ctx-a".to_string(),
                generation: 2,
                kind: "PersistentVolume".to_string(),
                namespace: None,
                name: "pv-data-01".to_string(),
            })
        );
    }

    #[test]
    fn test_resource_drawer_target_persistent_volume_claim_metadata_and_yaml_support() {
        let target = ResourceDrawerTarget::PersistentVolumeClaim {
            name: "data-pg-0".to_string(),
            namespace: "prod".to_string(),
        };
        assert_eq!(target.kind(), "PersistentVolumeClaim");
        assert_eq!(target.name(), "data-pg-0");
        assert_eq!(target.display_title(), "data-pg-0");
        assert_eq!(target.namespace(), Some("prod"));
        assert!(target.supports_live_yaml());

        let mut state = ResourceDrawerState::default();
        let cmd = state.open_or_switch(Some("ctx-a"), target, ResourceDrawerTabId::Yaml);
        assert_eq!(
            cmd,
            Some(ClusterBridgeCommand::LoadResourceYaml {
                cluster_id: "ctx-a".to_string(),
                generation: 2,
                kind: "PersistentVolumeClaim".to_string(),
                namespace: Some("prod".to_string()),
                name: "data-pg-0".to_string(),
            })
        );
    }

    #[test]
    fn test_resource_drawer_target_network_policy_supports_live_yaml_and_dispatches_load_command() {
        let target = ResourceDrawerTarget::NetworkPolicy {
            name: "allow-api".to_string(),
            namespace: "prod".to_string(),
        };
        assert_eq!(target.kind(), "NetworkPolicy");
        assert_eq!(target.name(), "allow-api");
        assert_eq!(target.display_title(), "allow-api");
        assert_eq!(target.namespace(), Some("prod"));
        assert!(target.supports_live_yaml());

        let mut state = ResourceDrawerState::default();
        let cmd = state.open_or_switch(Some("ctx-a"), target, ResourceDrawerTabId::Yaml);
        assert_eq!(
            cmd,
            Some(ClusterBridgeCommand::LoadResourceYaml {
                cluster_id: "ctx-a".to_string(),
                generation: 2,
                kind: "NetworkPolicy".to_string(),
                namespace: Some("prod".to_string()),
                name: "allow-api".to_string(),
            })
        );
    }

    #[test]
    fn test_resource_drawer_pod_security_and_quota_limit_yaml_targets() {
        let mut state = ResourceDrawerState::default();

        let psa_target = ResourceDrawerTarget::PodSecurity {
            name: "psa-prod".to_string(),
            namespace: "prod".to_string(),
        };
        assert_eq!(psa_target.kind(), "Namespace");
        assert_eq!(psa_target.name(), "prod");
        assert_eq!(psa_target.display_title(), "psa-prod");
        assert_eq!(psa_target.namespace(), None);
        let cmd = state.open_or_switch(Some("ctx-a"), psa_target, ResourceDrawerTabId::Yaml);
        assert_eq!(
            cmd,
            Some(ClusterBridgeCommand::LoadResourceYaml {
                cluster_id: "ctx-a".to_string(),
                generation: state.yaml_generation,
                kind: "Namespace".to_string(),
                namespace: None,
                name: "prod".to_string(),
            })
        );

        let rq_target = ResourceDrawerTarget::ResourceQuota {
            name: "compute-quota".to_string(),
            namespace: "prod".to_string(),
        };
        assert_eq!(rq_target.kind(), "ResourceQuota");
        assert_eq!(rq_target.namespace(), Some("prod"));
        let cmd = state.open_or_switch(Some("ctx-a"), rq_target, ResourceDrawerTabId::Yaml);
        assert_eq!(
            cmd,
            Some(ClusterBridgeCommand::LoadResourceYaml {
                cluster_id: "ctx-a".to_string(),
                generation: state.yaml_generation,
                kind: "ResourceQuota".to_string(),
                namespace: Some("prod".to_string()),
                name: "compute-quota".to_string(),
            })
        );

        let lr_target = ResourceDrawerTarget::LimitRange {
            name: "default-limits".to_string(),
            namespace: "prod".to_string(),
        };
        assert_eq!(lr_target.kind(), "LimitRange");
        assert_eq!(lr_target.namespace(), Some("prod"));
        let cmd = state.open_or_switch(Some("ctx-a"), lr_target, ResourceDrawerTabId::Yaml);
        assert_eq!(
            cmd,
            Some(ClusterBridgeCommand::LoadResourceYaml {
                cluster_id: "ctx-a".to_string(),
                generation: state.yaml_generation,
                kind: "LimitRange".to_string(),
                namespace: Some("prod".to_string()),
                name: "default-limits".to_string(),
            })
        );
    }

    #[test]
    fn test_drawer_uses_overlay_drop_shadow_across_styles() {
        use crate::theme::{AccentColor, SemanticColorsPreference, ThemeMode, UiStyle};
        use gpui::WindowAppearance;

        let flat_dark = OrbitTheme::resolve(
            ThemeMode::Dark,
            UiStyle::Flat,
            AccentColor::Blue,
            SemanticColorsPreference::default(),
            WindowAppearance::Dark,
        );
        let paper_light = OrbitTheme::resolve(
            ThemeMode::Light,
            UiStyle::Paper,
            AccentColor::Blue,
            SemanticColorsPreference::default(),
            WindowAppearance::Light,
        );
        let glass_dark = OrbitTheme::resolve(
            ThemeMode::Dark,
            UiStyle::Glass,
            AccentColor::Blue,
            SemanticColorsPreference::default(),
            WindowAppearance::Dark,
        );

        assert!(drawer_uses_drop_shadow(&flat_dark));
        assert!(drawer_uses_drop_shadow(&paper_light));
        assert!(drawer_uses_drop_shadow(&glass_dark));
    }

    #[test]
    fn test_drawer_overlay_style_uses_theme_layering_tokens_and_shadows() {
        use crate::theme::{AccentColor, SemanticColorsPreference, ThemeMode, UiStyle};
        use gpui::WindowAppearance;

        let themes = [
            OrbitTheme::resolve(
                ThemeMode::Dark,
                UiStyle::Flat,
                AccentColor::Blue,
                SemanticColorsPreference::default(),
                WindowAppearance::Dark,
            ),
            OrbitTheme::resolve(
                ThemeMode::Light,
                UiStyle::Paper,
                AccentColor::Blue,
                SemanticColorsPreference::default(),
                WindowAppearance::Light,
            ),
            OrbitTheme::resolve(
                ThemeMode::Dark,
                UiStyle::Glass,
                AccentColor::Blue,
                SemanticColorsPreference::default(),
                WindowAppearance::Dark,
            ),
        ];

        for theme in &themes {
            let style = resolve_drawer_overlay_style(theme);
            assert_eq!(style.panel_bg, theme.surface.overlay_bg);
            assert_eq!(style.border_color, theme.border.strong);
            assert_eq!(style.shadows, theme.style.overlay_shadows);
        }
    }

    #[test]
    fn test_render_resource_drawer_returns_none_when_closed_and_preserves_width_constraints() {
        use crate::theme::{AccentColor, SemanticColorsPreference, ThemeMode, UiStyle};
        use gpui::WindowAppearance;

        let theme = OrbitTheme::resolve(
            ThemeMode::Dark,
            UiStyle::Flat,
            AccentColor::Blue,
            SemanticColorsPreference::default(),
            WindowAppearance::Dark,
        );

        assert!(render_resource_drawer(false, None, &theme).is_none());

        assert_eq!(effective_drawer_width(200.0, 1400.0), MIN_DRAWER_WIDTH);
        assert_eq!(effective_drawer_width(1200.0, 2000.0), MAX_DRAWER_WIDTH);
        assert_eq!(
            effective_drawer_width(700.0, 800.0),
            800.0 - DRAWER_MIN_WORKSPACE_MARGIN
        );

        let mut state = ResourceDrawerState::default();
        state.start_resize();
        state.update_resize_from_window_x(1280.0, 640.0);
        assert_eq!(state.width, 640.0);
        state.stop_resize();
        assert!(!state.is_resizing);
    }

    #[test]
    fn test_close_if_deleted_matches_namespaced_cluster_scoped_and_event_targets() {
        let mut state = ResourceDrawerState::default();
        state.open_or_switch(
            Some("c1"),
            ResourceDrawerTarget::Deployment {
                name: "api".to_string(),
                namespace: "prod".to_string(),
            },
            ResourceDrawerTabId::Overview,
        );
        assert!(!state.close_if_deleted("Deployment", "staging", "api"));
        assert!(!state.close_if_deleted("Pod", "prod", "api"));
        assert!(state.is_open);
        assert!(state.close_if_deleted("Deployment", "prod", "api"));
        assert!(!state.is_open);

        state.open_or_switch(
            Some("c1"),
            ResourceDrawerTarget::Node {
                name: "worker-1".to_string(),
            },
            ResourceDrawerTabId::Overview,
        );
        assert!(state.close_if_deleted("Node", "", "worker-1"));
        assert!(!state.is_open);

        state.open_or_switch(
            Some("c1"),
            ResourceDrawerTarget::Namespace {
                name: "staging".to_string(),
            },
            ResourceDrawerTabId::Overview,
        );
        assert!(state.close_if_deleted("Namespace", "", "staging"));
        assert!(!state.is_open);

        state.open_or_switch(
            Some("c1"),
            ResourceDrawerTarget::Event {
                uid: "u1".to_string(),
                name: "api.123".to_string(),
                reason: "Pulled".to_string(),
                namespace: "prod".to_string(),
            },
            ResourceDrawerTabId::Overview,
        );
        assert!(!state.close_if_deleted("Event", "default", "api.123"));
        assert!(state.is_open);
        assert!(state.close_if_deleted("Event", "prod", "api.123"));
        assert!(!state.is_open);
    }

    #[gpui::test]
    fn test_render_resource_drawer_with_clipboard_title_action(cx: &mut gpui::TestAppContext) {
        use crate::theme::{AccentColor, SemanticColorsPreference, ThemeMode, UiStyle};
        use gpui::WindowAppearance;
        use crate::test_harness::TestWindowExt as _;

        struct DrawerHarness;

        impl gpui::Render for DrawerHarness {
            fn render(
                &mut self,
                _window: &mut Window,
                _cx: &mut gpui::Context<Self>,
            ) -> impl IntoElement {
                let theme = OrbitTheme::resolve(
                    ThemeMode::Dark,
                    UiStyle::Flat,
                    AccentColor::Blue,
                    SemanticColorsPreference::default(),
                    WindowAppearance::Dark,
                );
                let drawer = render_resource_drawer(
                    true,
                    Some(ResourceDrawerProps {
                        title: SharedString::from("api-deployment"),
                        kind: SharedString::from("Deployment"),
                        namespace: Some(SharedString::from("prod")),
                        age: Some(SharedString::from("2d")),
                        status: Some(SharedString::from("Running")),
                        tabs: vec![ResourceDrawerTabDef {
                            id: ResourceDrawerTabId::Overview,
                            label: SharedString::from("Overview"),
                            badge: None,
                        }],
                        active_tab: ResourceDrawerTabId::Overview,
                        width: DEFAULT_DRAWER_WIDTH,
                        window_width: 1280.0,
                        on_select_tab: Rc::new(|_, _, _| {}),
                        on_close: Rc::new(|_, _| {}),
                        on_start_resize: Rc::new(|_, _| {}),
                        on_copied_title: Some(Rc::new(|_, _, _| {})),
                        back_label: None,
                        on_navigate_back: None,
                        header_action: None,
                        body: div().into_any_element(),
                    }),
                    &theme,
                );
                div().size_full().children(drawer)
            }
        }

        let opened = cx.update(|cx| {
            orbit_ui::init(cx);
            let theme = OrbitTheme::resolve(
                ThemeMode::Dark,
                UiStyle::Flat,
                AccentColor::Blue,
                SemanticColorsPreference::default(),
                WindowAppearance::Dark,
            );
            crate::theme::ui_bridge::sync_ui_theme(&theme, cx);
            crate::test_harness::open_test_window(gpui::WindowOptions::default(), cx, |_window, cx| {
                cx.new(|_| DrawerHarness)
            })
        });
        let Ok((window, _view)) = opened else {
            panic!("failed to open test window");
        };

        cx.update(|cx| {
            let _ = window.update(cx, |_, window, cx| {
                window.render_frame(cx);
            });
        });
    }

    #[gpui::test]
    fn test_resource_drawer_tabbar_renders_overview_events_yaml_and_switches(
        cx: &mut gpui::TestAppContext,
    ) {
        use crate::test_harness::TestWindowExt as _;

        struct TabBarDrawerHarness {
            active_tab: ResourceDrawerTabId,
        }

        impl Render for TabBarDrawerHarness {
            fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let theme = OrbitTheme::get(cx).clone();
                let drawer = render_resource_drawer(
                    true,
                    Some(ResourceDrawerProps {
                        title: "api-server-0".into(),
                        kind: "Pod".into(),
                        namespace: Some("default".into()),
                        age: Some("2d".into()),
                        status: Some("Running".into()),
                        tabs: vec![
                            ResourceDrawerTabDef {
                                id: ResourceDrawerTabId::Overview,
                                label: "Overview".into(),
                                badge: None,
                            },
                            ResourceDrawerTabDef {
                                id: ResourceDrawerTabId::Events,
                                label: "Events".into(),
                                badge: Some("4".into()),
                            },
                            ResourceDrawerTabDef {
                                id: ResourceDrawerTabId::Yaml,
                                label: "YAML".into(),
                                badge: None,
                            },
                        ],
                        active_tab: self.active_tab.clone(),
                        width: DEFAULT_DRAWER_WIDTH,
                        window_width: 1200.0,
                        on_select_tab: Rc::new(|_, _, _| {}),
                        on_close: Rc::new(|_, _| {}),
                        on_start_resize: Rc::new(|_, _| {}),
                        on_copied_title: None,
                        back_label: None,
                        on_navigate_back: None,
                        header_action: None,
                        body: div().child("body").into_any_element(),
                    }),
                    &theme,
                );
                div().size_full().children(drawer)
            }
        }

        let opened = cx.update(|cx| {
            orbit_ui::init(cx);
            let theme = OrbitTheme::from_config(
                &orbit_core::config::OrbitConfig::default(),
                gpui::WindowAppearance::Dark,
            );
            cx.set_global(theme.clone());
            crate::theme::ui_bridge::sync_ui_theme(&theme, cx);
            crate::test_harness::open_test_window(gpui::WindowOptions::default(), cx, |_window, cx| {
                cx.new(|_| TabBarDrawerHarness {
                    active_tab: ResourceDrawerTabId::Overview,
                })
            })
        });
        let Ok((window, view)) = opened else {
            panic!("failed to open TabBarDrawerHarness window");
        };

        cx.update(|cx| {
            window
                .update(cx, |_, window, cx| {
                    window.render_frame(cx);
                    view.update(cx, |h, _| h.active_tab = ResourceDrawerTabId::Events);
                    window.render_frame(cx);
                    view.update(cx, |h, _| h.active_tab = ResourceDrawerTabId::Yaml);
                    window.render_frame(cx);
                })
                .expect("render resource drawer tabs");
        });
    }

    #[test]
    fn test_resource_drawer_resize_bounds_preserved() {
        assert_eq!(effective_drawer_width(100.0, 1400.0), MIN_DRAWER_WIDTH);
        assert_eq!(effective_drawer_width(1200.0, 1400.0), MAX_DRAWER_WIDTH);
        assert_eq!(
            effective_drawer_width(900.0, 1000.0),
            1000.0 - DRAWER_MIN_WORKSPACE_MARGIN
        );
    }

    #[test]
    fn test_resource_drawer_target_for_event_maps_supported_kinds_and_skips_unknown() {
        use orbit_core::kubernetes::models::EventInfo;

        let make_event = |kind: &str, name: &str, ns: &str| EventInfo {
            uid: "u1".to_string(),
            name: "ev-1".to_string(),
            time: "1m".to_string(),
            r#type: "Warning".to_string(),
            reason: "Failed".to_string(),
            object_name: name.to_string(),
            object_kind: kind.to_string(),
            message: "boom".to_string(),
            namespace: ns.to_string(),
            source: "kubelet".to_string(),
            first_seen: String::new(),
            last_seen: String::new(),
            count: 1,
            labels: Default::default(),
            annotations: Default::default(),
        };

        assert_eq!(
            resource_drawer_target_for_event(&make_event("Pod", "web-0", "prod")),
            Some(ResourceDrawerTarget::Pod {
                name: "web-0".to_string(),
                namespace: "prod".to_string(),
            })
        );
        assert_eq!(
            resource_drawer_target_for_event(&make_event("Node", "worker-1", "")),
            Some(ResourceDrawerTarget::Node {
                name: "worker-1".to_string(),
            })
        );
        assert_eq!(
            resource_drawer_target_for_event(&make_event("PersistentVolume", "pv-1", "")),
            Some(ResourceDrawerTarget::PersistentVolume {
                name: "pv-1".to_string(),
            })
        );
        assert_eq!(
            resource_drawer_target_for_event(&make_event("Namespace", "prod", "")),
            Some(ResourceDrawerTarget::Namespace {
                name: "prod".to_string(),
            })
        );
        assert_eq!(
            resource_drawer_target_for_event(&make_event("StorageClass", "gp3", "")),
            Some(ResourceDrawerTarget::StorageClass {
                name: "gp3".to_string(),
            })
        );
        // Missing namespace on namespaced kind -> None
        assert!(resource_drawer_target_for_event(&make_event("Deployment", "api", "")).is_none());
        // Empty object name -> None
        assert!(resource_drawer_target_for_event(&make_event("Node", "", "")).is_none());
        // Unknown kind -> None
        assert!(
            resource_drawer_target_for_event(&make_event("CustomFoo", "obj-1", "default"))
                .is_none()
        );
    }

    #[test]
    fn test_drawer_rollout_history_load_and_stale_rejection() {
        let mut state = ResourceDrawerState::default();
        let target = ResourceDrawerTarget::Deployment {
            name: "api".to_string(),
            namespace: "prod".to_string(),
        };
        assert!(target.supports_rollout_history());

        let cmd = state.open_or_switch(Some("c1"), target, ResourceDrawerTabId::RolloutHistory);
        let generation = match cmd {
            Some(ClusterBridgeCommand::LoadRolloutHistory {
                cluster_id,
                generation,
                kind,
                namespace,
                name,
            }) => {
                assert_eq!(cluster_id, "c1");
                assert_eq!(kind, "Deployment");
                assert_eq!(namespace, "prod");
                assert_eq!(name, "api");
                generation
            }
            other => panic!("expected LoadRolloutHistory, got {other:?}"),
        };
        assert_eq!(state.rollout_status, RolloutHistoryLoadStatus::Loading);

        let snap = RolloutHistorySnapshot {
            kind: "Deployment".to_string(),
            namespace: "prod".to_string(),
            name: "api".to_string(),
            current_revision: Some(2),
            paused: false,
            supports_pause: true,
            current_template_yaml: String::new(),
            revisions: Vec::new(),
        };

        assert!(!state.apply_rollout_history_loaded(
            "c1",
            generation.saturating_sub(1),
            "Deployment",
            "prod",
            "api",
            snap.clone(),
        ));
        assert!(!state.apply_rollout_history_loaded(
            "other-cluster",
            generation,
            "Deployment",
            "prod",
            "api",
            snap.clone(),
        ));
        assert!(state.apply_rollout_history_loaded(
            "c1",
            generation,
            "Deployment",
            "prod",
            "api",
            snap,
        ));
        assert_eq!(state.rollout_status, RolloutHistoryLoadStatus::Loaded);
        assert!(state.rollout_snapshot.is_some());
    }

    #[test]
    fn test_drawer_rollout_history_resets_on_target_switch() {
        let mut state = ResourceDrawerState::default();
        let dep_a = ResourceDrawerTarget::Deployment {
            name: "api-a".to_string(),
            namespace: "prod".to_string(),
        };
        let dep_b = ResourceDrawerTarget::Deployment {
            name: "api-b".to_string(),
            namespace: "prod".to_string(),
        };

        let _ = state.open_or_switch(Some("c1"), dep_a, ResourceDrawerTabId::RolloutHistory);
        let gen_a = state.rollout_generation;
        let _ = state.apply_rollout_history_loaded(
            "c1",
            gen_a,
            "Deployment",
            "prod",
            "api-a",
            RolloutHistorySnapshot {
                kind: "Deployment".to_string(),
                namespace: "prod".to_string(),
                name: "api-a".to_string(),
                current_revision: Some(1),
                paused: true,
                supports_pause: true,
                current_template_yaml: String::new(),
                revisions: Vec::new(),
            },
        );
        assert!(state.rollout_snapshot.is_some());

        let cmd_b = state.open_or_switch(Some("c1"), dep_b, ResourceDrawerTabId::Overview);
        assert!(cmd_b.is_none());
        assert!(state.rollout_generation > gen_a);
        assert_eq!(state.rollout_status, RolloutHistoryLoadStatus::Idle);
        assert!(state.rollout_snapshot.is_none());
        assert!(state.rollout_error.is_none());
    }

    #[test]
    fn test_drawer_target_events_query_scope_namespaced_vs_cluster_scoped() {
        let pod = ResourceDrawerTarget::Pod {
            name: "api-0".to_string(),
            namespace: "prod".to_string(),
        };
        let dep = ResourceDrawerTarget::Deployment {
            name: "api".to_string(),
            namespace: "default".to_string(),
        };
        let psp = ResourceDrawerTarget::PodSecurity {
            name: "restricted".to_string(),
            namespace: "team-a".to_string(),
        };
        let node = ResourceDrawerTarget::Node {
            name: "worker-1".to_string(),
        };
        let pv = ResourceDrawerTarget::PersistentVolume {
            name: "pv-data".to_string(),
        };
        let sc = ResourceDrawerTarget::StorageClass {
            name: "gp3".to_string(),
        };
        let ev = ResourceDrawerTarget::Event {
            uid: "u1".to_string(),
            name: "ev-1".to_string(),
            reason: "Pulled".to_string(),
            namespace: "default".to_string(),
        };
        let ns = ResourceDrawerTarget::Namespace {
            name: "default".to_string(),
        };
        let cr = ResourceDrawerTarget::CustomResource {
            spec: DynamicResourceSpec {
                crd_name: "widgets.example.io".to_string(),
                group: "example.io".to_string(),
                version: "v1".to_string(),
                plural: "widgets".to_string(),
                kind: "Widget".to_string(),
                scope: orbit_core::kubernetes::crds::CrdScope::Namespaced,
            },
            name: "w1".to_string(),
            namespace: Some("default".to_string()),
        };

        assert_eq!(
            pod.events_query_scope(),
            Some((Some("prod".to_string()), None))
        );
        assert_eq!(
            dep.events_query_scope(),
            Some((Some("default".to_string()), None))
        );
        assert_eq!(
            psp.events_query_scope(),
            Some((Some("team-a".to_string()), None))
        );
        assert_eq!(
            node.events_query_scope(),
            Some((None, Some("worker-1".to_string())))
        );
        assert_eq!(
            pv.events_query_scope(),
            Some((None, Some("pv-data".to_string())))
        );
        assert_eq!(
            sc.events_query_scope(),
            Some((None, Some("gp3".to_string())))
        );
        assert_eq!(ev.events_query_scope(), None);
        assert_eq!(ns.events_query_scope(), None);
        assert_eq!(cr.events_query_scope(), None);

        let sec_psa = ResourceDrawerTarget::SecurityPolicy {
            kind: "Namespace".to_string(),
            name: "restricted".to_string(),
            namespace: "team-b".to_string(),
        };
        let sec_cluster = ResourceDrawerTarget::SecurityPolicy {
            kind: "ValidatingWebhookConfiguration".to_string(),
            name: "policy-hook".to_string(),
            namespace: "-".to_string(),
        };
        assert_eq!(
            sec_psa.events_query_scope(),
            Some((Some("team-b".to_string()), None))
        );
        assert_eq!(
            sec_cluster.events_query_scope(),
            Some((None, Some("policy-hook".to_string())))
        );
    }

    #[test]
    fn test_drawer_events_lifecycle_and_generation_guard() {
        let mut state = ResourceDrawerState::default();
        let pod_a = ResourceDrawerTarget::Pod {
            name: "api-a".to_string(),
            namespace: "default".to_string(),
        };
        let pod_b = ResourceDrawerTarget::Pod {
            name: "api-b".to_string(),
            namespace: "prod".to_string(),
        };

        assert!(
            state
                .open_or_switch(Some("c1"), pod_a, ResourceDrawerTabId::Overview)
                .is_none()
        );
        let cmd_a = state.ensure_events_loaded(Some("c1"));
        assert!(matches!(
            cmd_a,
            Some(ClusterBridgeCommand::LoadResourceEvents {
                ref cluster_id,
                generation: 2,
                namespace: Some(ref ns),
                object_name: None,
            }) if cluster_id == "c1" && ns == "default"
        ));
        let gen_a = state.events_generation;
        assert_eq!(state.events_status, DrawerEventsLoadStatus::Loading);

        // Switching target bumps generation and clears prior state.
        assert!(
            state
                .open_or_switch(Some("c1"), pod_b, ResourceDrawerTabId::Overview)
                .is_none()
        );
        let gen_switch = state.events_generation;
        assert!(gen_switch > gen_a);
        assert_eq!(state.events_status, DrawerEventsLoadStatus::Idle);
        assert!(state.events.is_empty());

        let cmd_b = state.ensure_events_loaded(Some("c1"));
        assert!(cmd_b.is_some());
        let gen_b = state.events_generation;

        // Stale response from pod_a is rejected.
        assert!(!state.apply_events_loaded("c1", gen_a, Vec::new()));
        assert_eq!(state.events_status, DrawerEventsLoadStatus::Loading);

        // Matching response transitions to Loaded.
        let sample = EventInfo {
            uid: "ev-1".to_string(),
            name: "ev-1".to_string(),
            time: "1m".to_string(),
            r#type: "Normal".to_string(),
            reason: "Started".to_string(),
            object_name: "api-b".to_string(),
            object_kind: "Pod".to_string(),
            message: "Started container".to_string(),
            namespace: "prod".to_string(),
            source: "kubelet".to_string(),
            first_seen: String::new(),
            last_seen: String::new(),
            count: 1,
            labels: Default::default(),
            annotations: Default::default(),
        };
        assert!(state.apply_events_loaded("c1", gen_b, vec![sample]));
        assert_eq!(state.events_status, DrawerEventsLoadStatus::Loaded);
        assert_eq!(state.events.len(), 1);

        // Retry bumps generation and keeps existing events visible while loading.
        let retry_cmd = state.retry_events(Some("c1"));
        assert!(retry_cmd.is_some());
        let gen_retry = state.events_generation;
        assert!(gen_retry > gen_b);
        assert_eq!(state.events_status, DrawerEventsLoadStatus::Loading);
        assert_eq!(state.events.len(), 1);

        // Failure transitions to Error with message.
        assert!(state.apply_events_failed("c1", gen_retry, "Forbidden".to_string()));
        assert_eq!(state.events_status, DrawerEventsLoadStatus::Error);
        assert_eq!(state.events_error.as_deref(), Some("Forbidden"));
    }
}
