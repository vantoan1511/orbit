use gpui::assets::IconName;
use lucide_icons::Icon;
use orbit_core::kubernetes::crds::{CrdScope, DynamicResourceSpec};

use crate::theme::K8sResourceKind;

pub const ACTIVITY_BAR_WIDTH: f32 = 56.0;
pub const DEFAULT_PANEL_WIDTH: f32 = 260.0;
pub const MIN_PANEL_WIDTH: f32 = 180.0;
pub const MAX_PANEL_WIDTH: f32 = 600.0;
pub const COLLAPSE_THRESHOLD: f32 = 90.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SidebarCategory {
    Clusters,
    Core,
    Workloads,
    Network,
    Storage,
    Config,
    Security,
    Helm,
}

impl SidebarCategory {
    pub const ALL: [SidebarCategory; 8] = [
        SidebarCategory::Clusters,
        SidebarCategory::Core,
        SidebarCategory::Workloads,
        SidebarCategory::Network,
        SidebarCategory::Storage,
        SidebarCategory::Config,
        SidebarCategory::Security,
        SidebarCategory::Helm,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Clusters => "clusters",
            Self::Core => "core",
            Self::Workloads => "workloads",
            Self::Network => "network",
            Self::Storage => "storage",
            Self::Config => "config",
            Self::Security => "security",
            Self::Helm => "helm",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Clusters => "Clusters",
            Self::Core => "Overview & Core",
            Self::Workloads => "Workloads",
            Self::Network => "Network",
            Self::Storage => "Storage",
            Self::Config => "Config & Secrets",
            Self::Security => "Security",
            Self::Helm => "Helm",
        }
    }

    pub const fn icon(self) -> Icon {
        match self {
            Self::Clusters => Icon::Server,
            Self::Core => Icon::LayoutDashboard,
            Self::Workloads => Icon::Boxes,
            Self::Network => Icon::Network,
            Self::Storage => Icon::HardDrive,
            Self::Config => Icon::Settings2,
            Self::Security => Icon::ShieldCheck,
            Self::Helm => Icon::Ship,
        }
    }

    pub const fn kit_icon(self) -> IconName {
        match self {
            Self::Clusters => IconName::Server,
            Self::Core => IconName::LayoutDashboard,
            Self::Workloads => IconName::Boxes,
            Self::Network => IconName::Network,
            Self::Storage => IconName::HardDrive,
            Self::Config => IconName::Settings2,
            Self::Security => IconName::ShieldCheck,
            Self::Helm => IconName::Ship,
        }
    }

    pub const fn default_view(self) -> Option<WorkspaceView> {
        match self {
            Self::Clusters => None,
            Self::Core => Some(WorkspaceView::Overview),
            Self::Workloads => Some(WorkspaceView::Deployments),
            Self::Network => Some(WorkspaceView::Services),
            Self::Storage => Some(WorkspaceView::StorageOverview),
            Self::Config => Some(WorkspaceView::ConfigMaps),
            Self::Security => Some(WorkspaceView::SecurityOverview),
            Self::Helm => Some(WorkspaceView::HelmReleases),
        }
    }

    pub const fn nav_items(self) -> &'static [WorkspaceView] {
        match self {
            Self::Clusters => &[],
            Self::Core => &[
                WorkspaceView::Overview,
                WorkspaceView::Nodes,
                WorkspaceView::Namespaces,
                WorkspaceView::Events,
            ],
            Self::Workloads => &[
                WorkspaceView::WorkloadsOverview,
                WorkspaceView::Pods,
                WorkspaceView::Deployments,
                WorkspaceView::StatefulSets,
                WorkspaceView::DaemonSets,
                WorkspaceView::ReplicaSets,
                WorkspaceView::Jobs,
                WorkspaceView::CronJobs,
                WorkspaceView::Hpas,
            ],
            Self::Network => &[
                WorkspaceView::Services,
                WorkspaceView::Ingresses,
                WorkspaceView::PortForward,
            ],
            Self::Storage => &[
                WorkspaceView::StorageOverview,
                WorkspaceView::PersistentVolumes,
                WorkspaceView::PersistentVolumeClaims,
                WorkspaceView::StorageClasses,
            ],
            Self::Config => &[WorkspaceView::ConfigMaps, WorkspaceView::Secrets],
            Self::Security => &[
                WorkspaceView::SecurityOverview,
                WorkspaceView::NetworkPolicies,
                WorkspaceView::PodSecurity,
                WorkspaceView::ResourceQuotas,
                WorkspaceView::AdmissionWebhooks,
                WorkspaceView::ServiceAccounts,
                WorkspaceView::Roles,
                WorkspaceView::RoleBindings,
                WorkspaceView::ClusterRoles,
                WorkspaceView::ClusterRoleBindings,
            ],
            Self::Helm => &[WorkspaceView::HelmReleases],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WorkspaceView {
    Overview,
    Nodes,
    Namespaces,
    Events,
    WorkloadsOverview,
    Pods,
    Deployments,
    StatefulSets,
    DaemonSets,
    ReplicaSets,
    Jobs,
    CronJobs,
    Hpas,
    Services,
    Ingresses,
    PortForward,
    StorageOverview,
    PersistentVolumes,
    PersistentVolumeClaims,
    StorageClasses,
    ConfigMaps,
    Secrets,
    SecurityOverview,
    NetworkPolicies,
    PodSecurity,
    ResourceQuotas,
    AdmissionWebhooks,
    ServiceAccounts,
    Roles,
    RoleBindings,
    ClusterRoles,
    ClusterRoleBindings,
    HelmReleases,
    CustomResourceDefinitions,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LogsTabTarget {
    pub kind: String,
    pub namespace: String,
    pub name: String,
}

impl LogsTabTarget {
    pub fn tab_id(&self) -> String {
        format!("logs:{}:{}:{}", self.kind, self.namespace, self.name)
    }

    pub fn tab_label(&self) -> String {
        format!("Logs of {}", self.name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CustomResourceTabTarget {
    pub spec: DynamicResourceSpec,
}

impl CustomResourceTabTarget {
    pub fn tab_id(&self) -> String {
        format!(
            "cr:{}:{}:{}",
            self.spec.group, self.spec.version, self.spec.plural
        )
    }

    pub fn tab_label(&self) -> String {
        self.spec.kind.clone()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum EditTabMode {
    #[default]
    Edit,
    Create,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct EditTabTarget {
    pub kind: String,
    pub namespace: Option<String>,
    pub name: String,
    pub mode: EditTabMode,
    pub dynamic_spec: Option<DynamicResourceSpec>,
}

impl EditTabTarget {
    pub fn new_edit(
        kind: impl Into<String>,
        namespace: Option<String>,
        name: impl Into<String>,
    ) -> Self {
        Self {
            kind: kind.into(),
            namespace: namespace
                .map(|ns| ns.trim().to_string())
                .filter(|ns| !ns.is_empty()),
            name: name.into(),
            mode: EditTabMode::Edit,
            dynamic_spec: None,
        }
    }

    pub fn new_dynamic_edit(
        spec: DynamicResourceSpec,
        namespace: Option<String>,
        name: impl Into<String>,
    ) -> Self {
        let kind = spec.kind.clone();
        Self {
            kind,
            namespace: namespace
                .map(|ns| ns.trim().to_string())
                .filter(|ns| !ns.is_empty()),
            name: name.into(),
            mode: EditTabMode::Edit,
            dynamic_spec: Some(spec),
        }
    }

    pub fn new_create(kind: impl Into<String>, default_namespace: Option<String>) -> Self {
        Self {
            kind: kind.into(),
            namespace: default_namespace
                .map(|ns| ns.trim().to_string())
                .filter(|ns| !ns.is_empty()),
            name: String::new(),
            mode: EditTabMode::Create,
            dynamic_spec: None,
        }
    }

    pub fn new_clone(
        kind: impl Into<String>,
        namespace: Option<String>,
        source_name: impl Into<String>,
    ) -> Self {
        Self {
            kind: kind.into(),
            namespace: namespace
                .map(|ns| ns.trim().to_string())
                .filter(|ns| !ns.is_empty()),
            name: source_name.into(),
            mode: EditTabMode::Create,
            dynamic_spec: None,
        }
    }

    pub fn is_create(&self) -> bool {
        self.mode == EditTabMode::Create
    }

    pub fn is_clone(&self) -> bool {
        self.mode == EditTabMode::Create && !self.name.trim().is_empty()
    }

    pub fn tab_id(&self) -> String {
        let ns = self
            .namespace
            .as_deref()
            .map(str::trim)
            .filter(|ns| !ns.is_empty())
            .unwrap_or("_cluster");
        match self.mode {
            EditTabMode::Edit => format!("edit:{}:{}:{}", self.kind, ns, self.name),
            EditTabMode::Create if self.is_clone() => {
                format!("clone:{}:{}:{}", self.kind, ns, self.name)
            }
            EditTabMode::Create => format!("create:{}:{}", self.kind, ns),
        }
    }

    pub fn tab_label(&self) -> String {
        match self.mode {
            EditTabMode::Edit => format!("Edit {}", self.name),
            EditTabMode::Create if self.is_clone() => format!("Clone {}", self.name),
            EditTabMode::Create => format!("New {}", self.kind),
        }
    }

    pub fn is_cluster_scoped(&self) -> bool {
        self.namespace
            .as_deref()
            .map(str::trim)
            .is_none_or(str::is_empty)
    }

    pub fn subtitle(&self) -> String {
        let ns = self
            .namespace
            .as_deref()
            .map(str::trim)
            .filter(|ns| !ns.is_empty());
        match (self.mode, self.is_clone(), ns) {
            (EditTabMode::Edit, _, Some(ns)) => format!("{ns} / {}", self.name),
            (EditTabMode::Edit, _, None) => format!("Cluster-scoped / {}", self.name),
            (EditTabMode::Create, true, Some(ns)) => format!("{ns} / Clone {}", self.name),
            (EditTabMode::Create, true, None) => format!("Cluster-scoped / Clone {}", self.name),
            (EditTabMode::Create, false, Some(ns)) => format!("{ns} / New {}", self.kind),
            (EditTabMode::Create, false, None) => format!("Cluster-scoped / New {}", self.kind),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum WorkspaceTab {
    View(WorkspaceView),
    Logs(LogsTabTarget),
    Edit(EditTabTarget),
    CustomResource(CustomResourceTabTarget),
    MigrationWelcome,
    WhatsNew(String),
}

impl WorkspaceTab {
    pub fn tab_id(&self) -> String {
        match self {
            Self::View(view) => view.id().to_string(),
            Self::Logs(target) => target.tab_id(),
            Self::Edit(target) => target.tab_id(),
            Self::CustomResource(target) => target.tab_id(),
            Self::MigrationWelcome => "migration-welcome".to_string(),
            Self::WhatsNew(_) => "whats-new".to_string(),
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::View(view) => view.label().to_string(),
            Self::Logs(target) => target.tab_label(),
            Self::Edit(target) => target.tab_label(),
            Self::CustomResource(target) => target.tab_label(),
            Self::MigrationWelcome => "What's New in 1.0.0".to_string(),
            Self::WhatsNew(version) => format!("What's new in {version}"),
        }
    }

    pub fn icon(&self) -> Icon {
        match self {
            Self::View(view) => view.icon(),
            Self::Logs(_) => Icon::ScrollText,
            Self::Edit(target) if target.is_clone() => Icon::CopyPlus,
            Self::Edit(target) if target.is_create() => Icon::Plus,
            Self::Edit(_) => Icon::Pencil,
            Self::CustomResource(_) => Icon::Blocks,
            Self::MigrationWelcome | Self::WhatsNew(_) => Icon::Sparkles,
        }
    }

    pub fn as_view(&self) -> Option<WorkspaceView> {
        match self {
            Self::View(view) => Some(*view),
            Self::Logs(_)
            | Self::Edit(_)
            | Self::CustomResource(_)
            | Self::MigrationWelcome
            | Self::WhatsNew(_) => None,
        }
    }

    pub fn as_logs(&self) -> Option<&LogsTabTarget> {
        match self {
            Self::Logs(target) => Some(target),
            Self::View(_)
            | Self::Edit(_)
            | Self::CustomResource(_)
            | Self::MigrationWelcome
            | Self::WhatsNew(_) => None,
        }
    }

    pub fn as_edit(&self) -> Option<&EditTabTarget> {
        match self {
            Self::Edit(target) => Some(target),
            Self::View(_)
            | Self::Logs(_)
            | Self::CustomResource(_)
            | Self::MigrationWelcome
            | Self::WhatsNew(_) => None,
        }
    }

    pub fn as_custom_resource(&self) -> Option<&CustomResourceTabTarget> {
        match self {
            Self::CustomResource(target) => Some(target),
            Self::View(_)
            | Self::Logs(_)
            | Self::Edit(_)
            | Self::MigrationWelcome
            | Self::WhatsNew(_) => None,
        }
    }

    pub fn is_ephemeral(&self) -> bool {
        matches!(
            self,
            Self::Logs(_)
                | Self::Edit(_)
                | Self::CustomResource(_)
                | Self::MigrationWelcome
                | Self::WhatsNew(_)
        )
    }

    pub fn supports_namespace_filter(&self) -> bool {
        match self {
            Self::View(view) => view.supports_namespace_filter(),
            Self::CustomResource(target) => target.spec.scope == CrdScope::Namespaced,
            Self::Logs(_) | Self::Edit(_) | Self::MigrationWelcome | Self::WhatsNew(_) => false,
        }
    }
}

impl From<WorkspaceView> for WorkspaceTab {
    fn from(view: WorkspaceView) -> Self {
        Self::View(view)
    }
}

impl WorkspaceView {
    pub const ALL: [WorkspaceView; 34] = [
        Self::Overview,
        Self::Nodes,
        Self::Namespaces,
        Self::Events,
        Self::WorkloadsOverview,
        Self::Pods,
        Self::Deployments,
        Self::StatefulSets,
        Self::DaemonSets,
        Self::ReplicaSets,
        Self::Jobs,
        Self::CronJobs,
        Self::Hpas,
        Self::Services,
        Self::Ingresses,
        Self::PortForward,
        Self::StorageOverview,
        Self::PersistentVolumes,
        Self::PersistentVolumeClaims,
        Self::StorageClasses,
        Self::ConfigMaps,
        Self::Secrets,
        Self::SecurityOverview,
        Self::NetworkPolicies,
        Self::PodSecurity,
        Self::ResourceQuotas,
        Self::AdmissionWebhooks,
        Self::ServiceAccounts,
        Self::Roles,
        Self::RoleBindings,
        Self::ClusterRoles,
        Self::ClusterRoleBindings,
        Self::HelmReleases,
        Self::CustomResourceDefinitions,
    ];

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|view| view.id() == id)
    }

    pub const fn supports_namespace_filter(self) -> bool {
        match self {
            Self::Events
            | Self::WorkloadsOverview
            | Self::Pods
            | Self::Deployments
            | Self::StatefulSets
            | Self::DaemonSets
            | Self::ReplicaSets
            | Self::Jobs
            | Self::CronJobs
            | Self::Hpas
            | Self::Services
            | Self::Ingresses
            | Self::StorageOverview
            | Self::PersistentVolumeClaims
            | Self::ConfigMaps
            | Self::Secrets
            | Self::SecurityOverview
            | Self::NetworkPolicies
            | Self::PodSecurity
            | Self::ResourceQuotas
            | Self::ServiceAccounts
            | Self::Roles
            | Self::RoleBindings
            | Self::HelmReleases => true,
            Self::Overview
            | Self::Nodes
            | Self::Namespaces
            | Self::PortForward
            | Self::PersistentVolumes
            | Self::StorageClasses
            | Self::AdmissionWebhooks
            | Self::ClusterRoles
            | Self::ClusterRoleBindings
            | Self::CustomResourceDefinitions => false,
        }
    }

    pub const fn id(self) -> &'static str {
        match self {
            Self::Overview => "core-overview",
            Self::Nodes => "core-nodes",
            Self::Namespaces => "core-namespaces",
            Self::Events => "core-events",
            Self::WorkloadsOverview => "workloads-overview",
            Self::Pods => "workloads-pods",
            Self::Deployments => "workloads-deployments",
            Self::StatefulSets => "workloads-statefulsets",
            Self::DaemonSets => "workloads-daemonsets",
            Self::ReplicaSets => "workloads-replicasets",
            Self::Jobs => "workloads-jobs",
            Self::CronJobs => "workloads-cronjobs",
            Self::Hpas => "workloads-hpas",
            Self::Services => "network-services",
            Self::Ingresses => "network-ingresses",
            Self::PortForward => "network-port-forward",
            Self::StorageOverview => "storage-overview",
            Self::PersistentVolumes => "storage-pvs",
            Self::PersistentVolumeClaims => "storage-pvcs",
            Self::StorageClasses => "storage-classes",
            Self::ConfigMaps => "config-configmaps",
            Self::Secrets => "config-secrets",
            Self::SecurityOverview => "security-overview",
            Self::NetworkPolicies => "security-network",
            Self::PodSecurity => "security-pod-security",
            Self::ResourceQuotas => "security-resource",
            Self::AdmissionWebhooks => "security-admission",
            Self::ServiceAccounts => "security-service-accounts",
            Self::Roles => "security-roles",
            Self::RoleBindings => "security-role-bindings",
            Self::ClusterRoles => "security-cluster-roles",
            Self::ClusterRoleBindings => "security-cluster-role-bindings",
            Self::HelmReleases => "helm-releases",
            Self::CustomResourceDefinitions => "custom-resource-definitions",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Overview | Self::WorkloadsOverview | Self::StorageOverview | Self::SecurityOverview => {
                "Overview"
            }
            Self::Nodes => "Nodes",
            Self::Namespaces => "Namespaces",
            Self::Events => "Events",
            Self::Pods => "Pods",
            Self::Deployments => "Deployments",
            Self::StatefulSets => "StatefulSets",
            Self::DaemonSets => "DaemonSets",
            Self::ReplicaSets => "ReplicaSets",
            Self::Jobs => "Jobs",
            Self::CronJobs => "CronJobs",
            Self::Hpas => "HPAs",
            Self::Services => "Services",
            Self::Ingresses => "Ingresses",
            Self::PortForward => "Port Forward",
            Self::PersistentVolumes => "PersistentVolumes",
            Self::PersistentVolumeClaims => "Volume Claims",
            Self::StorageClasses => "StorageClasses",
            Self::ConfigMaps => "ConfigMaps",
            Self::Secrets => "Secrets",
            Self::NetworkPolicies => "Network Policies",
            Self::PodSecurity => "Pod Security",
            Self::ResourceQuotas => "Resource Quotas & Limits",
            Self::AdmissionWebhooks => "Admission Webhooks",
            Self::ServiceAccounts => "ServiceAccounts",
            Self::Roles => "Roles",
            Self::RoleBindings => "RoleBindings",
            Self::ClusterRoles => "ClusterRoles",
            Self::ClusterRoleBindings => "ClusterRoleBindings",
            Self::HelmReleases => "Releases",
            Self::CustomResourceDefinitions => "Definitions",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Self::Overview => "Cluster summary, health status, and active context diagnostics.",
            Self::Nodes => "Cluster nodes, capacity, conditions, and kubelet status.",
            Self::Namespaces => "Logical cluster partitions and namespace status.",
            Self::Events => "Real-time Kubernetes cluster events and warning stream.",
            Self::WorkloadsOverview => "Aggregate workload health across pods and controllers.",
            Self::Pods => "Running and scheduled pod instances across namespaces.",
            Self::Deployments => "Declarative rollout controllers for stateless workloads.",
            Self::StatefulSets => "Ordered, stateful workload controllers with stable identities.",
            Self::DaemonSets => "Node-level background workload controllers.",
            Self::ReplicaSets => "Pod replica count controllers managed by deployments.",
            Self::Jobs => "One-off batch execution tasks and completion status.",
            Self::CronJobs => "Scheduled recurring batch jobs and run history.",
            Self::Hpas => "Horizontal Pod Autoscalers and scaling metrics.",
            Self::Services => "ClusterIP, NodePort, and LoadBalancer service endpoints.",
            Self::Ingresses => "HTTP/HTTPS routing rules and ingress controllers.",
            Self::PortForward => "Active local-to-cluster port forwarding tunnels.",
            Self::StorageOverview => "Storage capacity, volumes, and provisioning overview.",
            Self::PersistentVolumes => "Cluster-wide provisioned storage volumes.",
            Self::PersistentVolumeClaims => "Namespace-scoped persistent storage requests.",
            Self::StorageClasses => "Dynamic storage provisioner classes and reclaim policies.",
            Self::ConfigMaps => "Non-sensitive configuration key-value data.",
            Self::Secrets => "Encrypted credentials, TLS certificates, and tokens.",
            Self::SecurityOverview => "Cluster policy posture and security controls overview.",
            Self::NetworkPolicies => "Pod-level ingress and egress firewall rules.",
            Self::PodSecurity => "Pod security standards and admission enforcement.",
            Self::ResourceQuotas => "Namespace CPU, memory, and object count limits.",
            Self::AdmissionWebhooks => "Mutating and validating admission webhook configurations.",
            Self::ServiceAccounts => "Namespace-scoped identities for pods and workloads.",
            Self::Roles => "Namespace-scoped RBAC permission rules.",
            Self::RoleBindings => "Bindings granting Roles or ClusterRoles within a namespace.",
            Self::ClusterRoles => "Cluster-scoped RBAC permission rules and aggregations.",
            Self::ClusterRoleBindings => "Cluster-wide bindings granting ClusterRoles to subjects.",
            Self::HelmReleases => "Helm v3 releases, values, rendered manifests, and revision history.",
            Self::CustomResourceDefinitions => "Cluster Custom Resource Definitions, versions, and OpenAPI schemas.",
        }
    }

    pub const fn category(self) -> Option<SidebarCategory> {
        match self {
            Self::Overview | Self::Nodes | Self::Namespaces | Self::Events => {
                Some(SidebarCategory::Core)
            }
            Self::WorkloadsOverview
            | Self::Pods
            | Self::Deployments
            | Self::StatefulSets
            | Self::DaemonSets
            | Self::ReplicaSets
            | Self::Jobs
            | Self::CronJobs
            | Self::Hpas => Some(SidebarCategory::Workloads),
            Self::Services | Self::Ingresses | Self::PortForward => {
                Some(SidebarCategory::Network)
            }
            Self::StorageOverview
            | Self::PersistentVolumes
            | Self::PersistentVolumeClaims
            | Self::StorageClasses => Some(SidebarCategory::Storage),
            Self::ConfigMaps | Self::Secrets => Some(SidebarCategory::Config),
            Self::SecurityOverview
            | Self::NetworkPolicies
            | Self::PodSecurity
            | Self::ResourceQuotas
            | Self::AdmissionWebhooks
            | Self::ServiceAccounts
            | Self::Roles
            | Self::RoleBindings
            | Self::ClusterRoles
            | Self::ClusterRoleBindings => Some(SidebarCategory::Security),
            Self::HelmReleases => Some(SidebarCategory::Helm),
            Self::CustomResourceDefinitions => None,
        }
    }

    pub const fn icon(self) -> Icon {
        match self {
            Self::Overview => Icon::LayoutDashboard,
            Self::Nodes => Icon::Server,
            Self::Namespaces => Icon::FolderOpen,
            Self::Events => Icon::Activity,
            Self::WorkloadsOverview => Icon::Boxes,
            Self::Pods => Icon::Box,
            Self::Deployments => Icon::Layers,
            Self::StatefulSets => Icon::Database,
            Self::DaemonSets => Icon::Ghost,
            Self::ReplicaSets => Icon::Copy,
            Self::Jobs => Icon::Hammer,
            Self::CronJobs => Icon::Clock,
            Self::Hpas => Icon::TrendingUp,
            Self::Services => Icon::Network,
            Self::Ingresses => Icon::Globe,
            Self::PortForward => Icon::Cable,
            Self::StorageOverview => Icon::HardDrive,
            Self::PersistentVolumes => Icon::Archive,
            Self::PersistentVolumeClaims => Icon::FileDown,
            Self::StorageClasses => Icon::Settings2,
            Self::ConfigMaps => Icon::FileJson,
            Self::Secrets => Icon::KeyRound,
            Self::SecurityOverview => Icon::ShieldCheck,
            Self::NetworkPolicies => Icon::Network,
            Self::PodSecurity => Icon::ShieldAlert,
            Self::ResourceQuotas => Icon::Sliders,
            Self::AdmissionWebhooks => Icon::Webhook,
            Self::ServiceAccounts => Icon::UserCog,
            Self::Roles => Icon::Shield,
            Self::RoleBindings => Icon::Link2,
            Self::ClusterRoles => Icon::ShieldPlus,
            Self::ClusterRoleBindings => Icon::Link,
            Self::HelmReleases => Icon::Package,
            Self::CustomResourceDefinitions => Icon::Blocks,
        }
    }

    pub const fn kit_icon(self) -> IconName {
        match self {
            Self::Overview => IconName::LayoutDashboard,
            Self::Nodes => IconName::Server,
            Self::Namespaces => IconName::FolderOpen,
            Self::Events => IconName::Activity,
            Self::WorkloadsOverview => IconName::Boxes,
            Self::Pods => IconName::Box,
            Self::Deployments => IconName::Layers,
            Self::StatefulSets => IconName::Database,
            Self::DaemonSets => IconName::Ghost,
            Self::ReplicaSets => IconName::Copy,
            Self::Jobs => IconName::Hammer,
            Self::CronJobs => IconName::Clock,
            Self::Hpas => IconName::TrendingUp,
            Self::Services => IconName::Network,
            Self::Ingresses => IconName::Globe,
            Self::PortForward => IconName::Cable,
            Self::StorageOverview => IconName::HardDrive,
            Self::PersistentVolumes => IconName::Archive,
            Self::PersistentVolumeClaims => IconName::FileDown,
            Self::StorageClasses => IconName::Settings2,
            Self::ConfigMaps => IconName::FileBraces,
            Self::Secrets => IconName::KeyRound,
            Self::SecurityOverview => IconName::ShieldCheck,
            Self::NetworkPolicies => IconName::Network,
            Self::PodSecurity => IconName::ShieldAlert,
            Self::ResourceQuotas => IconName::SlidersHorizontal,
            Self::AdmissionWebhooks => IconName::Webhook,
            Self::ServiceAccounts => IconName::UserCog,
            Self::Roles => IconName::Shield,
            Self::RoleBindings => IconName::Link2,
            Self::ClusterRoles => IconName::ShieldPlus,
            Self::ClusterRoleBindings => IconName::Link,
            Self::HelmReleases => IconName::Package,
            Self::CustomResourceDefinitions => IconName::Blocks,
        }
    }

    pub const fn resource_kind(self) -> Option<K8sResourceKind> {
        match self {
            Self::Nodes => Some(K8sResourceKind::Node),
            Self::Pods => Some(K8sResourceKind::Pod),
            Self::Deployments => Some(K8sResourceKind::Deployment),
            Self::StatefulSets => Some(K8sResourceKind::StatefulSet),
            Self::DaemonSets => Some(K8sResourceKind::DaemonSet),
            Self::ReplicaSets => Some(K8sResourceKind::ReplicaSet),
            Self::Jobs | Self::CronJobs => Some(K8sResourceKind::Job),
            Self::Hpas => Some(K8sResourceKind::Hpa),
            Self::Services => Some(K8sResourceKind::Service),
            Self::Ingresses => Some(K8sResourceKind::Ingress),
            Self::ConfigMaps => Some(K8sResourceKind::ConfigMap),
            Self::Secrets => Some(K8sResourceKind::Secret),
            _ => None,
        }
    }

    pub const fn breadcrumb(self) -> (&'static str, &'static str) {
        match self.category() {
            Some(category) => (category.label(), self.label()),
            None => ("Orbit", self.label()),
        }
    }

    pub const fn search_keywords(self) -> &'static [&'static str] {
        match self {
            Self::Overview => &["home", "summary", "dashboard"],
            Self::Nodes => &["no", "node", "hosts"],
            Self::Namespaces => &["ns", "namespace"],
            Self::Events => &["ev", "event", "warnings"],
            Self::WorkloadsOverview => &["workloads", "workload"],
            Self::Pods => &["po", "pod", "containers"],
            Self::Deployments => &["deploy", "deployments", "dp"],
            Self::StatefulSets => &["sts", "stateful"],
            Self::DaemonSets => &["ds", "daemon"],
            Self::ReplicaSets => &["rs", "replica"],
            Self::Jobs => &["job", "batch"],
            Self::CronJobs => &["cj", "cron", "schedule"],
            Self::Hpas => &["hpa", "autoscale", "autoscaler"],
            Self::Services => &["svc", "service", "endpoints"],
            Self::Ingresses => &["ing", "ingress", "routes"],
            Self::PortForward => &["pf", "port", "forward", "tunnel"],
            Self::StorageOverview => &["storage"],
            Self::PersistentVolumes => &["pv", "volumes"],
            Self::PersistentVolumeClaims => &["pvc", "claims"],
            Self::StorageClasses => &["sc", "storageclass"],
            Self::ConfigMaps => &["cm", "config", "configmap"],
            Self::Secrets => &["sec", "secret", "credentials"],
            Self::SecurityOverview => &["security", "rbac"],
            Self::NetworkPolicies => &["netpol", "networkpolicy", "firewall"],
            Self::PodSecurity => &["pss", "psa", "podsecurity"],
            Self::ResourceQuotas => &["quota", "limits", "limitrange"],
            Self::AdmissionWebhooks => &["webhook", "admission", "mutating", "validating"],
            Self::ServiceAccounts => &["sa", "serviceaccount", "serviceaccounts", "rbac", "identity"],
            Self::Roles => &["role", "roles", "rbac", "permissions"],
            Self::RoleBindings => &["rb", "rolebinding", "rolebindings", "rbac", "binding"],
            Self::ClusterRoles => &["cr", "clusterrole", "clusterroles", "rbac", "permissions"],
            Self::ClusterRoleBindings => &["crb", "clusterrolebinding", "clusterrolebindings", "rbac"],
            Self::HelmReleases => &["helm", "release", "releases", "chart", "charts"],
            Self::CustomResourceDefinitions => &["crd", "crds", "custom", "customresource", "definitions"],
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SidebarLayoutState {
    pub active_category: SidebarCategory,
    pub active_view: WorkspaceView,
    pub is_collapsed: bool,
    pub panel_width: f32,
    pub last_valid_width: f32,
    pub is_resizing: bool,
}

impl Default for SidebarLayoutState {
    fn default() -> Self {
        Self::new()
    }
}

impl SidebarLayoutState {
    pub fn new() -> Self {
        Self {
            active_category: SidebarCategory::Clusters,
            active_view: WorkspaceView::Overview,
            is_collapsed: false,
            panel_width: DEFAULT_PANEL_WIDTH,
            last_valid_width: DEFAULT_PANEL_WIDTH,
            is_resizing: false,
        }
    }

    pub fn visible_panel_category(&self) -> Option<SidebarCategory> {
        if self.is_collapsed {
            None
        } else {
            Some(self.active_category)
        }
    }

    pub fn toggle_category(&mut self, category: SidebarCategory) {
        if self.active_category == category {
            self.is_collapsed = !self.is_collapsed;
        } else {
            self.active_category = category;
            self.is_collapsed = false;
            if let Some(default_view) = category.default_view() {
                self.active_view = default_view;
            }
        }
    }

    pub fn select_view(&mut self, view: WorkspaceView) {
        self.active_view = view;
        if let Some(category) = view.category() {
            self.active_category = category;
        }
    }

    pub fn sync_for_view(&mut self, view: Option<WorkspaceView>) {
        match view {
            Some(v) => self.select_view(v),
            None => {
                self.active_view = WorkspaceView::Overview;
            }
        }
    }

    pub fn toggle_collapse(&mut self) {
        if self.is_collapsed {
            self.is_collapsed = false;
            self.panel_width = self
                .last_valid_width
                .clamp(MIN_PANEL_WIDTH, MAX_PANEL_WIDTH);
        } else {
            self.is_collapsed = true;
        }
    }

    pub fn begin_resize(&mut self) {
        self.is_resizing = true;
    }

    pub fn update_resize_from_window_x(&mut self, window_x: f32) -> bool {
        if !self.is_resizing {
            return false;
        }
        let raw_width = window_x;
        if raw_width < COLLAPSE_THRESHOLD {
            let changed = !self.is_collapsed;
            self.is_collapsed = true;
            changed
        } else {
            let clamped = raw_width.clamp(MIN_PANEL_WIDTH, MAX_PANEL_WIDTH);
            let changed =
                self.is_collapsed || (self.panel_width - clamped).abs() > f32::EPSILON;
            self.is_collapsed = false;
            self.panel_width = clamped;
            self.last_valid_width = clamped;
            changed
        }
    }

    pub fn end_resize(&mut self) {
        self.is_resizing = false;
    }

    pub fn on_cluster_connected(&mut self) {
        if !self.is_collapsed && self.active_category == SidebarCategory::Clusters {
            self.active_category = SidebarCategory::Core;
            self.active_view = WorkspaceView::Overview;
        }
    }

    pub fn on_cluster_disconnected(&mut self) {
        if !self.is_collapsed {
            self.active_category = SidebarCategory::Clusters;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_edit_tab_target_id_label_and_cluster_scoped_subtitle() {
        let namespaced =
            EditTabTarget::new_edit("ConfigMap", Some("default".to_string()), "app-config");
        assert_eq!(namespaced.tab_id(), "edit:ConfigMap:default:app-config");
        assert_eq!(namespaced.tab_label(), "Edit app-config");
        assert_eq!(namespaced.subtitle(), "default / app-config");
        assert!(!namespaced.is_cluster_scoped());

        let tab = WorkspaceTab::Edit(namespaced.clone());
        assert_eq!(tab.tab_id(), "edit:ConfigMap:default:app-config");
        assert_eq!(tab.label(), "Edit app-config");
        assert_eq!(char::from(tab.icon()), char::from(Icon::Pencil));
        assert_eq!(tab.as_edit(), Some(&namespaced));
        assert_eq!(tab.as_view(), None);
        assert_eq!(tab.as_logs(), None);
        assert!(tab.is_ephemeral());

        let cluster = EditTabTarget::new_edit("StorageClass", None, "fast-ssd");
        assert_eq!(cluster.tab_id(), "edit:StorageClass:_cluster:fast-ssd");
        assert_eq!(cluster.subtitle(), "Cluster-scoped / fast-ssd");
        assert!(cluster.is_cluster_scoped());
    }

    #[test]
    fn test_sidebar_categories_and_workspace_views_match_orbit_navigation_tree() {
        assert_eq!(
            SidebarCategory::ALL,
            [
                SidebarCategory::Clusters,
                SidebarCategory::Core,
                SidebarCategory::Workloads,
                SidebarCategory::Network,
                SidebarCategory::Storage,
                SidebarCategory::Config,
                SidebarCategory::Security,
                SidebarCategory::Helm,
            ]
        );
        assert_eq!(SidebarCategory::ALL.len(), 8);
        assert_eq!(WorkspaceView::ALL.len(), 34);
        assert_eq!(WorkspaceView::from_id("logs-main"), None);
        assert!(
            SidebarCategory::ALL
                .iter()
                .all(|category| category.id() != "logs")
        );

        assert!(SidebarCategory::Clusters.nav_items().is_empty());
        assert_eq!(SidebarCategory::Clusters.default_view(), None);

        for category in SidebarCategory::ALL.iter().copied() {
            if category == SidebarCategory::Clusters {
                continue;
            }
            let items = category.nav_items();
            assert!(!items.is_empty(), "{category:?} must have nav items");
            let default_view = category
                .default_view()
                .expect("non-cluster category must have default view");
            assert!(
                items.contains(&default_view),
                "{category:?} default view must be in nav_items"
            );
            for item in items {
                assert_eq!(item.category(), Some(category));
                assert!(!item.id().is_empty());
                assert!(!item.label().is_empty());
                assert!(!item.description().is_empty());
            }
        }

        assert_eq!(
            WorkspaceView::Pods.resource_kind(),
            Some(K8sResourceKind::Pod)
        );
        assert_eq!(
            WorkspaceView::Deployments.resource_kind(),
            Some(K8sResourceKind::Deployment)
        );
        assert_eq!(
            WorkspaceView::Services.resource_kind(),
            Some(K8sResourceKind::Service)
        );
        assert_eq!(
            WorkspaceView::Ingresses.resource_kind(),
            Some(K8sResourceKind::Ingress)
        );
        assert_eq!(
            WorkspaceView::ConfigMaps.resource_kind(),
            Some(K8sResourceKind::ConfigMap)
        );
        assert_eq!(
            WorkspaceView::Secrets.resource_kind(),
            Some(K8sResourceKind::Secret)
        );
        assert_eq!(
            WorkspaceView::Nodes.resource_kind(),
            Some(K8sResourceKind::Node)
        );
        assert_eq!(
            WorkspaceView::Hpas.resource_kind(),
            Some(K8sResourceKind::Hpa)
        );
    }

    #[test]
    fn test_sidebar_categories_and_workspace_views_map_lucide_icons() {
        use lucide_icons::Icon;

        assert_eq!(
            char::from(SidebarCategory::Clusters.icon()),
            char::from(Icon::Server)
        );
        assert_eq!(
            char::from(SidebarCategory::Core.icon()),
            char::from(Icon::LayoutDashboard)
        );
        assert_eq!(
            char::from(SidebarCategory::Workloads.icon()),
            char::from(Icon::Boxes)
        );
        assert_eq!(
            char::from(SidebarCategory::Network.icon()),
            char::from(Icon::Network)
        );
        assert_eq!(
            char::from(SidebarCategory::Storage.icon()),
            char::from(Icon::HardDrive)
        );
        assert_eq!(
            char::from(SidebarCategory::Config.icon()),
            char::from(Icon::Settings2)
        );
        assert_eq!(
            char::from(SidebarCategory::Security.icon()),
            char::from(Icon::ShieldCheck)
        );

        for category in SidebarCategory::ALL {
            for view in category.nav_items() {
                assert_ne!(char::from(view.icon()), '\0');
            }
        }

        assert_eq!(
            char::from(WorkspaceView::Pods.icon()),
            char::from(Icon::Box)
        );
        assert_eq!(
            char::from(WorkspaceView::Deployments.icon()),
            char::from(Icon::Layers)
        );
        assert_eq!(
            char::from(WorkspaceView::Services.icon()),
            char::from(Icon::Network)
        );
        assert_eq!(
            char::from(WorkspaceView::Secrets.icon()),
            char::from(Icon::KeyRound)
        );
    }

    #[test]
    fn test_sidebar_categories_and_workspace_views_map_kit_icons() {
        use gpui::AssetSource as _;

        let assets = gpui::assets::AllAssets;
        for category in SidebarCategory::ALL {
            let path = category.kit_icon().path();
            assert!(!path.is_empty(), "{category:?} kit_icon path must not be empty");
            assert!(
                path.ends_with(".svg"),
                "{category:?} kit_icon path must end with .svg, got {path}"
            );
            assert!(
                assets.load(path.as_ref()).ok().flatten().is_some(),
                "{category:?} kit_icon SVG {path} must exist in AllAssets"
            );
        }

        for view in WorkspaceView::ALL {
            let path = view.kit_icon().path();
            assert!(!path.is_empty(), "{view:?} kit_icon path must not be empty");
            assert!(
                path.ends_with(".svg"),
                "{view:?} kit_icon path must end with .svg, got {path}"
            );
            assert!(
                assets.load(path.as_ref()).ok().flatten().is_some(),
                "{view:?} kit_icon SVG {path} must exist in AllAssets"
            );
        }

        assert_eq!(
            WorkspaceView::ConfigMaps.kit_icon().path().as_ref(),
            "icons/file-braces.svg"
        );
        assert_eq!(
            WorkspaceView::ResourceQuotas.kit_icon().path().as_ref(),
            "icons/sliders-horizontal.svg"
        );
    }

    #[test]
    fn test_toggle_category_switches_view_and_collapses_when_clicking_active() {
        let mut sidebar = SidebarLayoutState::new();
        assert_eq!(sidebar.active_category, SidebarCategory::Clusters);
        assert_eq!(sidebar.active_view, WorkspaceView::Overview);
        assert!(!sidebar.is_collapsed);
        assert_eq!(sidebar.panel_width, DEFAULT_PANEL_WIDTH);

        sidebar.toggle_category(SidebarCategory::Workloads);
        assert!(!sidebar.is_collapsed);
        assert_eq!(sidebar.active_category, SidebarCategory::Workloads);
        assert_eq!(sidebar.active_view, WorkspaceView::Deployments);

        sidebar.select_view(WorkspaceView::Pods);
        assert_eq!(sidebar.active_view, WorkspaceView::Pods);
        assert_eq!(sidebar.active_category, SidebarCategory::Workloads);

        // Clicking active category while expanded collapses while preserving active_view
        sidebar.toggle_category(SidebarCategory::Workloads);
        assert!(sidebar.is_collapsed);
        assert_eq!(sidebar.visible_panel_category(), None);
        assert_eq!(sidebar.active_view, WorkspaceView::Pods);

        // Clicking active category again re-expands with active_view preserved
        sidebar.toggle_category(SidebarCategory::Workloads);
        assert!(!sidebar.is_collapsed);
        assert_eq!(
            sidebar.visible_panel_category(),
            Some(SidebarCategory::Workloads)
        );
        assert_eq!(sidebar.active_view, WorkspaceView::Pods);
    }

    #[test]
    fn test_drag_resize_clamps_bounds_and_auto_collapses_below_threshold() {
        let mut sidebar = SidebarLayoutState::new();

        sidebar.begin_resize();
        assert!(sidebar.is_resizing);

        sidebar.update_resize_from_window_x(340.0);
        assert_eq!(sidebar.panel_width, 340.0);
        assert_eq!(sidebar.last_valid_width, 340.0);
        assert!(!sidebar.is_collapsed);

        sidebar.update_resize_from_window_x(900.0);
        assert_eq!(sidebar.panel_width, MAX_PANEL_WIDTH);
        assert_eq!(sidebar.last_valid_width, MAX_PANEL_WIDTH);

        sidebar.update_resize_from_window_x(120.0);
        assert_eq!(sidebar.panel_width, MIN_PANEL_WIDTH);
        assert_eq!(sidebar.last_valid_width, MIN_PANEL_WIDTH);

        sidebar.update_resize_from_window_x(50.0);
        assert!(sidebar.is_collapsed);

        sidebar.end_resize();
        assert!(!sidebar.is_resizing);

        sidebar.toggle_collapse();
        assert!(!sidebar.is_collapsed);
        assert_eq!(sidebar.panel_width, MIN_PANEL_WIDTH);

        // Cluster connected transitions Clusters -> Core when expanded
        sidebar.on_cluster_connected();
        assert_eq!(sidebar.active_category, SidebarCategory::Core);
        assert_eq!(sidebar.active_view, WorkspaceView::Overview);

        // Does not auto-expand when collapsed
        let mut collapsed = SidebarLayoutState::new();
        collapsed.toggle_collapse();
        assert!(collapsed.is_collapsed);
        collapsed.on_cluster_connected();
        assert!(collapsed.is_collapsed);
        assert_eq!(collapsed.active_category, SidebarCategory::Clusters);
    }

    #[test]
    fn test_workspace_view_id_roundtrip_and_sidebar_sync_for_view() {
        assert_eq!(WorkspaceView::ALL.len(), 34);
        for view in WorkspaceView::ALL {
            assert_eq!(
                WorkspaceView::from_id(view.id()),
                Some(view),
                "from_id failed for {:?}",
                view
            );
        }
        assert_eq!(WorkspaceView::from_id("unknown"), None);
        assert_eq!(WorkspaceView::from_id("settings"), None);

        let mut sidebar = SidebarLayoutState::new();
        sidebar.sync_for_view(Some(WorkspaceView::Deployments));
        assert_eq!(sidebar.active_view, WorkspaceView::Deployments);
        assert_eq!(sidebar.active_category, SidebarCategory::Workloads);

        sidebar.sync_for_view(None);
        assert_eq!(sidebar.active_view, WorkspaceView::Overview);
        assert_eq!(sidebar.active_category, SidebarCategory::Workloads);
    }

    #[test]
    fn test_sidebar_on_cluster_disconnected_returns_to_clusters_unless_collapsed() {
        let mut sidebar = SidebarLayoutState::new();
        sidebar.select_view(WorkspaceView::Deployments);
        assert_eq!(sidebar.active_category, SidebarCategory::Workloads);

        sidebar.on_cluster_disconnected();
        assert_eq!(sidebar.active_category, SidebarCategory::Clusters);

        // Collapsed sidebar keeps its active_category
        let mut collapsed = SidebarLayoutState::new();
        collapsed.select_view(WorkspaceView::WorkloadsOverview);
        collapsed.toggle_collapse();
        collapsed.on_cluster_disconnected();
        assert_eq!(collapsed.active_category, SidebarCategory::Workloads);
    }

    #[test]
    fn test_supports_namespace_filter_for_views_and_tabs() {
        let namespaced = [
            WorkspaceView::Events,
            WorkspaceView::WorkloadsOverview,
            WorkspaceView::Pods,
            WorkspaceView::Deployments,
            WorkspaceView::StatefulSets,
            WorkspaceView::DaemonSets,
            WorkspaceView::ReplicaSets,
            WorkspaceView::Jobs,
            WorkspaceView::CronJobs,
            WorkspaceView::Hpas,
            WorkspaceView::Services,
            WorkspaceView::Ingresses,
            WorkspaceView::StorageOverview,
            WorkspaceView::PersistentVolumeClaims,
            WorkspaceView::ConfigMaps,
            WorkspaceView::Secrets,
            WorkspaceView::SecurityOverview,
            WorkspaceView::NetworkPolicies,
            WorkspaceView::PodSecurity,
            WorkspaceView::ResourceQuotas,
            WorkspaceView::ServiceAccounts,
            WorkspaceView::Roles,
            WorkspaceView::RoleBindings,
            WorkspaceView::HelmReleases,
        ];
        let non_namespaced = [
            WorkspaceView::Overview,
            WorkspaceView::Nodes,
            WorkspaceView::Namespaces,
            WorkspaceView::PortForward,
            WorkspaceView::PersistentVolumes,
            WorkspaceView::StorageClasses,
            WorkspaceView::AdmissionWebhooks,
            WorkspaceView::ClusterRoles,
            WorkspaceView::ClusterRoleBindings,
            WorkspaceView::CustomResourceDefinitions,
        ];

        assert_eq!(namespaced.len() + non_namespaced.len(), WorkspaceView::ALL.len());
        for view in namespaced {
            assert!(view.supports_namespace_filter(), "{:?} should support namespace filter", view);
            assert!(WorkspaceTab::View(view).supports_namespace_filter());
        }
        for view in non_namespaced {
            assert!(!view.supports_namespace_filter(), "{:?} should not support namespace filter", view);
            assert!(!WorkspaceTab::View(view).supports_namespace_filter());
        }

        assert!(!WorkspaceTab::Logs(LogsTabTarget {
            kind: "Pod".to_string(),
            namespace: "default".to_string(),
            name: "api-0".to_string(),
        })
        .supports_namespace_filter());
        assert!(!WorkspaceTab::Edit(EditTabTarget::new_edit(
            "Deployment",
            Some("default".to_string()),
            "api",
        ))
        .supports_namespace_filter());
    }

    #[test]
    fn test_edit_tab_target_create_mode_identity_label_and_icon() {
        let create_ns = EditTabTarget::new_create("Deployment", Some("staging".to_string()));
        assert!(create_ns.is_create());
        assert_eq!(create_ns.tab_id(), "create:Deployment:staging");
        assert_eq!(create_ns.tab_label(), "New Deployment");
        assert_eq!(create_ns.subtitle(), "staging / New Deployment");
        let create_tab = WorkspaceTab::Edit(create_ns.clone());
        assert!(matches!(create_tab.icon(), Icon::Plus));
        assert!(create_tab.is_ephemeral());

        let create_cluster = EditTabTarget::new_create("StorageClass", None);
        assert_eq!(create_cluster.tab_id(), "create:StorageClass:_cluster");
        assert_eq!(create_cluster.tab_label(), "New StorageClass");
        assert_eq!(create_cluster.subtitle(), "Cluster-scoped / New StorageClass");

        let edit_target = EditTabTarget::new_edit("Deployment", Some("staging".to_string()), "");
        assert!(!edit_target.is_create());
        assert_ne!(create_ns, edit_target);
        assert_ne!(create_ns.tab_id(), edit_target.tab_id());
        assert!(matches!(WorkspaceTab::Edit(edit_target).icon(), Icon::Pencil));
    }

    #[test]
    fn test_edit_tab_target_clone_identity_and_labels() {
        let clone_ns = EditTabTarget::new_clone("Deployment", Some("prod".to_string()), "api");
        assert!(clone_ns.is_create());
        assert!(clone_ns.is_clone());
        assert_eq!(clone_ns.tab_id(), "clone:Deployment:prod:api");
        assert_eq!(clone_ns.tab_label(), "Clone api");
        assert_eq!(clone_ns.subtitle(), "prod / Clone api");

        let clone_tab = WorkspaceTab::Edit(clone_ns.clone());
        assert!(matches!(clone_tab.icon(), Icon::CopyPlus));
        assert!(clone_tab.is_ephemeral());

        let clone_cluster = EditTabTarget::new_clone("StorageClass", None, "fast-ssd");
        assert!(clone_cluster.is_create());
        assert!(clone_cluster.is_clone());
        assert_eq!(clone_cluster.tab_id(), "clone:StorageClass:_cluster:fast-ssd");
        assert_eq!(clone_cluster.tab_label(), "Clone fast-ssd");
        assert_eq!(clone_cluster.subtitle(), "Cluster-scoped / Clone fast-ssd");

        let create_target = EditTabTarget::new_create("Deployment", Some("prod".to_string()));
        let edit_target = EditTabTarget::new_edit("Deployment", Some("prod".to_string()), "api");
        assert!(!create_target.is_clone());
        assert!(!edit_target.is_clone());
        assert_ne!(clone_ns.tab_id(), create_target.tab_id());
        assert_ne!(clone_ns.tab_id(), edit_target.tab_id());
    }
}
