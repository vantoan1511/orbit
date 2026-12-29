mod render;

use std::rc::Rc;

use gpui::{App, SharedString, Window};
use lucide_icons::Icon;
use orbit_core::kubernetes::models::ClusterInfo;

use crate::components::resource_drawer::ResourceDrawerTarget;
use crate::navigation::WorkspaceView;
use crate::state::WorkspaceResourcesState;
use crate::theme::K8sResourceKind;

pub use render::render_command_palette_overlay;

pub const MAX_PALETTE_RESULTS: usize = 100;
pub const EMPTY_QUERY_RESOURCE_CAP: usize = 15;

pub type CommandPaletteActionCallback = Rc<dyn Fn(CommandPaletteAction, &mut Window, &mut App)>;
pub type CommandPaletteCategoryCallback =
    Rc<dyn Fn(Option<CommandPaletteCategory>, &mut Window, &mut App)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandPaletteCategory {
    Resource,
    View,
    Cluster,
    Namespace,
    Action,
}

impl CommandPaletteCategory {
    pub const ALL: [Self; 5] = [
        Self::Resource,
        Self::View,
        Self::Cluster,
        Self::Namespace,
        Self::Action,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Resource => "Resources",
            Self::View => "Views",
            Self::Cluster => "Clusters",
            Self::Namespace => "Namespaces",
            Self::Action => "Actions",
        }
    }

    pub const fn id(self) -> &'static str {
        match self {
            Self::Resource => "resources",
            Self::View => "views",
            Self::Cluster => "clusters",
            Self::Namespace => "namespaces",
            Self::Action => "actions",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandPaletteAction {
    OpenResource {
        view: WorkspaceView,
        target: ResourceDrawerTarget,
    },
    NavigateView(WorkspaceView),
    SwitchCluster(String),
    SelectAllNamespaces,
    ToggleNamespace(String),
    RefreshWorkspace,
    ToggleSidebar,
    ToggleTerminal,
    NewLocalTerminal,
    OpenSettings,
    AddCluster,
    DisconnectCluster,
    ClearNamespaceFilter,
}

#[derive(Debug, Clone)]
pub struct CommandPaletteItem {
    pub id: SharedString,
    pub category: CommandPaletteCategory,
    pub label: SharedString,
    pub subtitle: SharedString,
    pub badge: Option<SharedString>,
    pub keywords: Vec<String>,
    pub icon: Icon,
    pub resource_kind: Option<K8sResourceKind>,
    pub shortcut: Option<&'static str>,
    pub is_active: bool,
    pub action: CommandPaletteAction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandPaletteKeyResult {
    Ignored,
    Handled,
    Close,
    Execute(usize),
}

#[derive(Debug, Clone, Default)]
pub struct CommandPaletteState {
    pub is_open: bool,
    pub query: String,
    pub selected_index: usize,
    pub category_filter: Option<CommandPaletteCategory>,
}

impl CommandPaletteState {
    pub fn open(&mut self) {
        self.is_open = true;
        self.query.clear();
        self.selected_index = 0;
        self.category_filter = None;
    }

    pub fn close(&mut self) {
        self.is_open = false;
        self.query.clear();
        self.selected_index = 0;
        self.category_filter = None;
    }

    pub fn toggle(&mut self) -> bool {
        if self.is_open {
            self.close();
            false
        } else {
            self.open();
            true
        }
    }

    pub fn set_query(&mut self, query: String) {
        if self.query != query {
            self.query = query;
            self.selected_index = 0;
        }
    }

    pub fn clear_query(&mut self) {
        self.query.clear();
        self.selected_index = 0;
    }

    pub fn set_category_filter(&mut self, filter: Option<CommandPaletteCategory>) {
        self.category_filter = filter;
        self.selected_index = 0;
    }

    pub fn cycle_category_filter(&mut self) {
        let next = match self.category_filter {
            None => Some(CommandPaletteCategory::ALL[0]),
            Some(current) => CommandPaletteCategory::ALL
                .iter()
                .position(|&c| c == current)
                .and_then(|idx| CommandPaletteCategory::ALL.get(idx + 1).copied()),
        };
        self.set_category_filter(next);
    }

    pub fn cycle_category_filter_prev(&mut self) {
        let prev = match self.category_filter {
            None => CommandPaletteCategory::ALL.last().copied(),
            Some(current) => CommandPaletteCategory::ALL
                .iter()
                .position(|&c| c == current)
                .and_then(|idx| idx.checked_sub(1))
                .and_then(|idx| CommandPaletteCategory::ALL.get(idx).copied()),
        };
        self.set_category_filter(prev);
    }

    pub fn filter_items(&self, catalog: &[CommandPaletteItem]) -> Vec<CommandPaletteItem> {
        let trimmed = self.query.trim();
        if trimmed.is_empty() {
            return self.filter_empty_query(catalog);
        }

        let tokens: Vec<&str> = trimmed.split_whitespace().collect();
        let mut scored: Vec<(i32, usize, CommandPaletteItem)> = catalog
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                self.category_filter
                    .is_none_or(|cat| item.category == cat)
            })
            .filter_map(|(idx, item)| {
                score_item_tokens(&tokens, item).map(|score| (score, idx, item.clone()))
            })
            .collect();

        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        scored.truncate(MAX_PALETTE_RESULTS);
        group_scored_by_category(scored)
    }

    fn filter_empty_query(&self, catalog: &[CommandPaletteItem]) -> Vec<CommandPaletteItem> {
        let mut out = Vec::with_capacity(catalog.len().min(MAX_PALETTE_RESULTS));
        let mut resource_count = 0usize;

        for item in catalog {
            if let Some(cat) = self.category_filter {
                if item.category != cat {
                    continue;
                }
            } else if item.category == CommandPaletteCategory::Resource {
                if resource_count >= EMPTY_QUERY_RESOURCE_CAP {
                    continue;
                }
                resource_count += 1;
            }

            out.push(item.clone());
            if out.len() >= MAX_PALETTE_RESULTS {
                break;
            }
        }
        out
    }

    pub fn handle_key_input(
        &mut self,
        key: &str,
        _key_char: Option<&str>,
        filtered_len: usize,
    ) -> CommandPaletteKeyResult {
        if !self.is_open {
            return CommandPaletteKeyResult::Ignored;
        }
        match key {
            "escape" => {
                self.close();
                CommandPaletteKeyResult::Close
            }
            "tab" => {
                self.cycle_category_filter();
                CommandPaletteKeyResult::Handled
            }
            "enter" => {
                if filtered_len > 0 {
                    CommandPaletteKeyResult::Execute(self.selected_index.min(filtered_len - 1))
                } else {
                    CommandPaletteKeyResult::Handled
                }
            }
            "down" => {
                if filtered_len > 0 {
                    let current = self.selected_index.min(filtered_len - 1);
                    self.selected_index = (current + 1) % filtered_len;
                }
                CommandPaletteKeyResult::Handled
            }
            "up" => {
                if filtered_len > 0 {
                    let current = self.selected_index.min(filtered_len - 1);
                    self.selected_index = if current == 0 {
                        filtered_len - 1
                    } else {
                        current - 1
                    };
                }
                CommandPaletteKeyResult::Handled
            }
            _ => CommandPaletteKeyResult::Ignored,
        }
    }
}

fn score_item_token(token: &str, item: &CommandPaletteItem) -> Option<i32> {
    let mut best = fuzzy_match_score(token, item.label.as_ref()).map(|s| s + 40);
    if let Some(badge_score) = item
        .badge
        .as_deref()
        .and_then(|badge| fuzzy_match_score(token, badge))
    {
        let adjusted = badge_score + 20;
        best = Some(best.map_or(adjusted, |cur| cur.max(adjusted)));
    }
    if let Some(sub_score) = fuzzy_match_score(token, item.subtitle.as_ref()) {
        best = Some(best.map_or(sub_score, |cur| cur.max(sub_score)));
    }
    if let Some(cat_score) = fuzzy_match_score(token, item.category.label()) {
        let adjusted = cat_score - 20;
        best = Some(best.map_or(adjusted, |cur| cur.max(adjusted)));
    }
    for kw in &item.keywords {
        if let Some(kw_score) = fuzzy_match_score(token, kw) {
            let adjusted = kw_score + 10;
            best = Some(best.map_or(adjusted, |cur| cur.max(adjusted)));
        }
    }
    best
}

fn score_item_tokens(tokens: &[&str], item: &CommandPaletteItem) -> Option<i32> {
    let mut total = 0i32;
    for token in tokens {
        total += score_item_token(token, item)?;
    }
    Some(total)
}

fn category_rank(category: CommandPaletteCategory) -> usize {
    CommandPaletteCategory::ALL
        .iter()
        .position(|&c| c == category)
        .unwrap_or(CommandPaletteCategory::ALL.len())
}

/// Groups pre-sorted `(score, orig_idx, item)` matches by category ordered by each
/// category's highest-scoring item, keeping the single best match at index 0 while
/// ensuring each category header renders at most once.
fn group_scored_by_category(
    scored: Vec<(i32, usize, CommandPaletteItem)>,
) -> Vec<CommandPaletteItem> {
    let mut groups: Vec<(CommandPaletteCategory, i32, Vec<CommandPaletteItem>)> = Vec::new();
    for (score, _, item) in scored {
        if let Some(group) = groups.iter_mut().find(|(cat, _, _)| *cat == item.category) {
            group.2.push(item);
        } else {
            groups.push((item.category, score, vec![item]));
        }
    }
    groups.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| category_rank(a.0).cmp(&category_rank(b.0)))
    });
    groups.into_iter().flat_map(|(_, _, items)| items).collect()
}

pub fn fuzzy_match_score(query: &str, candidate: &str) -> Option<i32> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Some(0);
    }
    let c = candidate.to_ascii_lowercase();
    if c == q {
        return Some(1000);
    }
    if c.starts_with(&q) {
        let len_penalty = (c.len() as i32 - q.len() as i32).max(0);
        return Some(500 - len_penalty);
    }
    if let Some(pos) = c.find(&q) {
        let is_boundary = pos == 0 || !c.as_bytes()[pos - 1].is_ascii_alphanumeric();
        let boundary_bonus = if is_boundary { 60 } else { 0 };
        let len_penalty = (c.len() as i32 - q.len() as i32).max(0);
        return Some(300 + boundary_bonus - (pos as i32) * 2 - len_penalty);
    }

    let q_chars: Vec<char> = q.chars().collect();
    let c_chars: Vec<char> = c.chars().collect();
    let mut qi = 0;
    let mut score: i32 = 100;
    let mut prev_match: Option<usize> = None;

    for (ci, &ch) in c_chars.iter().enumerate() {
        if qi < q_chars.len() && ch == q_chars[qi] {
            if let Some(prev) = prev_match {
                if ci == prev + 1 {
                    score += 25;
                } else {
                    score -= ((ci - prev - 1) as i32) * 2;
                }
            }
            if ci == 0 || !c_chars[ci - 1].is_ascii_alphanumeric() {
                score += 40;
            }
            prev_match = Some(ci);
            qi += 1;
        }
    }

    if qi == q_chars.len() {
        let len_penalty = (c_chars.len() as i32 - q_chars.len() as i32).max(0);
        Some(score - len_penalty)
    } else {
        None
    }
}

struct ResourceItemMeta {
    kind_label: &'static str,
    id_prefix: &'static str,
    view: WorkspaceView,
    icon: Icon,
    resource_kind: Option<K8sResourceKind>,
    aliases: &'static [&'static str],
}

fn push_resource_item(
    items: &mut Vec<CommandPaletteItem>,
    meta: &ResourceItemMeta,
    name: &str,
    namespace: Option<&str>,
    target: ResourceDrawerTarget,
) {
    let mut keywords: Vec<String> = meta.aliases.iter().map(|s| (*s).to_string()).collect();
    let badge = namespace.filter(|ns| !ns.is_empty()).map(|ns| {
        keywords.push(ns.to_string());
        SharedString::from(ns.to_string())
    });
    let id = match namespace.filter(|ns| !ns.is_empty()) {
        Some(ns) => format!("cmd-res-{}/{ns}/{name}", meta.id_prefix),
        None => format!("cmd-res-{}/{name}", meta.id_prefix),
    };
    items.push(CommandPaletteItem {
        id: SharedString::from(id),
        category: CommandPaletteCategory::Resource,
        label: SharedString::from(name.to_string()),
        subtitle: SharedString::from(meta.kind_label),
        badge,
        keywords,
        icon: meta.icon,
        resource_kind: meta.resource_kind,
        shortcut: None,
        is_active: false,
        action: CommandPaletteAction::OpenResource {
            view: meta.view,
            target,
        },
    });
}

fn append_resource_items(items: &mut Vec<CommandPaletteItem>, resources: &WorkspaceResourcesState) {
    macro_rules! index_namespaced {
        ($slice:expr, $kind:literal, $prefix:literal, $view:expr, $icon:expr, $k8s:expr, $aliases:expr, |$r:ident| $target:expr) => {{
            const META: ResourceItemMeta = ResourceItemMeta {
                kind_label: $kind,
                id_prefix: $prefix,
                view: $view,
                icon: $icon,
                resource_kind: $k8s,
                aliases: $aliases,
            };
            for $r in $slice {
                push_resource_item(items, &META, &$r.name, Some(&$r.namespace), $target);
            }
        }};
    }
    macro_rules! index_cluster {
        ($slice:expr, $kind:literal, $prefix:literal, $view:expr, $icon:expr, $k8s:expr, $aliases:expr, |$r:ident| $target:expr) => {{
            const META: ResourceItemMeta = ResourceItemMeta {
                kind_label: $kind,
                id_prefix: $prefix,
                view: $view,
                icon: $icon,
                resource_kind: $k8s,
                aliases: $aliases,
            };
            for $r in $slice {
                push_resource_item(items, &META, &$r.name, None, $target);
            }
        }};
    }

    index_namespaced!(&resources.pods.pods, "Pod", "pod", WorkspaceView::Pods, Icon::Box, Some(K8sResourceKind::Pod), &["po", "pod", "pods"], |p| ResourceDrawerTarget::Pod { name: p.name.clone(), namespace: p.namespace.clone() });
    index_namespaced!(&resources.deployments.deployments, "Deployment", "deploy", WorkspaceView::Deployments, Icon::Layers, Some(K8sResourceKind::Deployment), &["deploy", "deployment", "deployments"], |d| ResourceDrawerTarget::Deployment { name: d.name.clone(), namespace: d.namespace.clone() });
    index_namespaced!(&resources.statefulsets.statefulsets, "StatefulSet", "sts", WorkspaceView::StatefulSets, Icon::Database, Some(K8sResourceKind::StatefulSet), &["sts", "statefulset", "statefulsets"], |s| ResourceDrawerTarget::StatefulSet { name: s.name.clone(), namespace: s.namespace.clone() });
    index_namespaced!(&resources.daemonsets.daemonsets, "DaemonSet", "ds", WorkspaceView::DaemonSets, Icon::Ghost, Some(K8sResourceKind::DaemonSet), &["ds", "daemonset", "daemonsets"], |d| ResourceDrawerTarget::DaemonSet { name: d.name.clone(), namespace: d.namespace.clone() });
    index_namespaced!(&resources.replicasets.replicasets, "ReplicaSet", "rs", WorkspaceView::ReplicaSets, Icon::Copy, Some(K8sResourceKind::ReplicaSet), &["rs", "replicaset", "replicasets"], |r| ResourceDrawerTarget::ReplicaSet { name: r.name.clone(), namespace: r.namespace.clone() });
    index_namespaced!(&resources.jobs.jobs, "Job", "job", WorkspaceView::Jobs, Icon::Hammer, Some(K8sResourceKind::Job), &["job", "jobs"], |j| ResourceDrawerTarget::Job { name: j.name.clone(), namespace: j.namespace.clone() });
    index_namespaced!(&resources.cronjobs.cronjobs, "CronJob", "cj", WorkspaceView::CronJobs, Icon::Clock, Some(K8sResourceKind::Job), &["cj", "cronjob", "cronjobs"], |cj| ResourceDrawerTarget::CronJob { name: cj.name.clone(), namespace: cj.namespace.clone() });
    index_namespaced!(&resources.services.services, "Service", "svc", WorkspaceView::Services, Icon::Network, Some(K8sResourceKind::Service), &["svc", "service", "services"], |s| ResourceDrawerTarget::Service { name: s.name.clone(), namespace: s.namespace.clone() });
    index_namespaced!(&resources.ingresses.ingresses, "Ingress", "ing", WorkspaceView::Ingresses, Icon::Globe, Some(K8sResourceKind::Ingress), &["ing", "ingress", "ingresses"], |i| ResourceDrawerTarget::Ingress { name: i.name.clone(), namespace: i.namespace.clone() });
    index_namespaced!(&resources.network_policies.network_policies, "NetworkPolicy", "netpol", WorkspaceView::NetworkPolicies, Icon::Network, None, &["netpol", "networkpolicy", "networkpolicies"], |np| ResourceDrawerTarget::NetworkPolicy { name: np.name.clone(), namespace: np.namespace.clone() });
    index_namespaced!(&resources.configmaps.configmaps, "ConfigMap", "cm", WorkspaceView::ConfigMaps, Icon::FileJson, Some(K8sResourceKind::ConfigMap), &["cm", "configmap", "configmaps"], |cm| ResourceDrawerTarget::ConfigMap { name: cm.name.clone(), namespace: cm.namespace.clone() });
    index_namespaced!(&resources.secrets.secrets, "Secret", "secret", WorkspaceView::Secrets, Icon::KeyRound, Some(K8sResourceKind::Secret), &["secret", "secrets"], |sec| ResourceDrawerTarget::Secret { name: sec.name.clone(), namespace: sec.namespace.clone() });
    index_cluster!(&resources.persistent_volumes.persistent_volumes, "PersistentVolume", "pv", WorkspaceView::PersistentVolumes, Icon::Archive, None, &["pv", "pvs", "persistentvolume", "persistentvolumes"], |pv| ResourceDrawerTarget::PersistentVolume { name: pv.name.clone() });
    index_namespaced!(&resources.persistent_volume_claims.persistent_volume_claims, "PersistentVolumeClaim", "pvc", WorkspaceView::PersistentVolumeClaims, Icon::FileDown, None, &["pvc", "pvcs", "persistentvolumeclaim", "persistentvolumeclaims"], |pvc| ResourceDrawerTarget::PersistentVolumeClaim { name: pvc.name.clone(), namespace: pvc.namespace.clone() });
    index_cluster!(&resources.list_views.storage_classes.classes, "StorageClass", "sc", WorkspaceView::StorageClasses, Icon::Settings2, None, &["sc", "storageclass", "storageclasses"], |sc| ResourceDrawerTarget::StorageClass { name: sc.name.clone() });
    index_cluster!(&resources.nodes.nodes, "Node", "node", WorkspaceView::Nodes, Icon::Server, Some(K8sResourceKind::Node), &["no", "node", "nodes"], |n| ResourceDrawerTarget::Node { name: n.name.clone() });
    index_namespaced!(&resources.list_views.hpas.hpas, "HPA", "hpa", WorkspaceView::Hpas, Icon::TrendingUp, Some(K8sResourceKind::Hpa), &["hpa", "hpas", "horizontalpodautoscaler"], |h| ResourceDrawerTarget::Hpa { name: h.name.clone(), namespace: h.namespace.clone() });

    const RESOURCE_QUOTA: ResourceItemMeta = ResourceItemMeta {
        kind_label: "ResourceQuota",
        id_prefix: "rq",
        view: WorkspaceView::ResourceQuotas,
        icon: Icon::Sliders,
        resource_kind: None,
        aliases: &["quota", "rq", "resourcequota", "resourcequotas"],
    };
    const LIMIT_RANGE: ResourceItemMeta = ResourceItemMeta {
        kind_label: "LimitRange",
        id_prefix: "lr",
        view: WorkspaceView::ResourceQuotas,
        icon: Icon::Sliders,
        resource_kind: None,
        aliases: &["limits", "limitrange", "limitranges"],
    };
    for p in &resources.resource_quotas.policies {
        if p.kind.eq_ignore_ascii_case("LimitRange") {
            push_resource_item(
                items,
                &LIMIT_RANGE,
                &p.name,
                Some(&p.namespace),
                ResourceDrawerTarget::LimitRange {
                    name: p.name.clone(),
                    namespace: p.namespace.clone(),
                },
            );
        } else {
            push_resource_item(
                items,
                &RESOURCE_QUOTA,
                &p.name,
                Some(&p.namespace),
                ResourceDrawerTarget::ResourceQuota {
                    name: p.name.clone(),
                    namespace: p.namespace.clone(),
                },
            );
        }
    }

    const MUTATING_WEBHOOK: ResourceItemMeta = ResourceItemMeta {
        kind_label: "AdmissionWebhook",
        id_prefix: "mwc",
        view: WorkspaceView::AdmissionWebhooks,
        icon: Icon::Webhook,
        resource_kind: None,
        aliases: &["webhook", "admission", "admissionwebhook", "mutating"],
    };
    const VALIDATING_WEBHOOK: ResourceItemMeta = ResourceItemMeta {
        kind_label: "AdmissionWebhook",
        id_prefix: "vwc",
        view: WorkspaceView::AdmissionWebhooks,
        icon: Icon::Webhook,
        resource_kind: None,
        aliases: &["webhook", "admission", "admissionwebhook", "validating"],
    };
    for p in &resources.list_views.admission_webhooks.policies {
        let is_mutating = p.kind.eq_ignore_ascii_case("MutatingWebhookConfiguration");
        let meta = if is_mutating {
            &MUTATING_WEBHOOK
        } else {
            &VALIDATING_WEBHOOK
        };
        push_resource_item(
            items,
            meta,
            &p.name,
            None,
            ResourceDrawerTarget::AdmissionWebhook {
                is_mutating,
                name: p.name.clone(),
            },
        );
    }

    const SERVICE_ACCOUNT: ResourceItemMeta = ResourceItemMeta {
        kind_label: "ServiceAccount",
        id_prefix: "sa",
        view: WorkspaceView::ServiceAccounts,
        icon: Icon::UserCog,
        resource_kind: None,
        aliases: &["sa", "serviceaccount", "serviceaccounts", "rbac"],
    };
    for sa in &resources.list_views.service_accounts.service_accounts {
        push_resource_item(
            items,
            &SERVICE_ACCOUNT,
            &sa.name,
            Some(&sa.namespace),
            ResourceDrawerTarget::ServiceAccount {
                name: sa.name.clone(),
                namespace: sa.namespace.clone(),
            },
        );
    }

    const ROLE: ResourceItemMeta = ResourceItemMeta {
        kind_label: "Role",
        id_prefix: "role",
        view: WorkspaceView::Roles,
        icon: Icon::Shield,
        resource_kind: None,
        aliases: &["role", "roles", "rbac"],
    };
    for role in &resources.list_views.roles.roles {
        push_resource_item(
            items,
            &ROLE,
            &role.name,
            Some(&role.namespace),
            ResourceDrawerTarget::Role {
                name: role.name.clone(),
                namespace: role.namespace.clone(),
            },
        );
    }

    const ROLE_BINDING: ResourceItemMeta = ResourceItemMeta {
        kind_label: "RoleBinding",
        id_prefix: "rb",
        view: WorkspaceView::RoleBindings,
        icon: Icon::Link2,
        resource_kind: None,
        aliases: &["rb", "rolebinding", "rolebindings", "rbac"],
    };
    for rb in &resources.list_views.role_bindings.role_bindings {
        push_resource_item(
            items,
            &ROLE_BINDING,
            &rb.name,
            Some(&rb.namespace),
            ResourceDrawerTarget::RoleBinding {
                name: rb.name.clone(),
                namespace: rb.namespace.clone(),
            },
        );
    }

    const CLUSTER_ROLE: ResourceItemMeta = ResourceItemMeta {
        kind_label: "ClusterRole",
        id_prefix: "cr",
        view: WorkspaceView::ClusterRoles,
        icon: Icon::ShieldPlus,
        resource_kind: None,
        aliases: &["cr", "clusterrole", "clusterroles", "rbac"],
    };
    for cr in &resources.list_views.cluster_roles.cluster_roles {
        push_resource_item(
            items,
            &CLUSTER_ROLE,
            &cr.name,
            None,
            ResourceDrawerTarget::ClusterRole {
                name: cr.name.clone(),
            },
        );
    }

    const CLUSTER_ROLE_BINDING: ResourceItemMeta = ResourceItemMeta {
        kind_label: "ClusterRoleBinding",
        id_prefix: "crb",
        view: WorkspaceView::ClusterRoleBindings,
        icon: Icon::Link,
        resource_kind: None,
        aliases: &["crb", "clusterrolebinding", "clusterrolebindings", "rbac"],
    };
    for crb in &resources
        .list_views
        .cluster_role_bindings
        .cluster_role_bindings
    {
        push_resource_item(
            items,
            &CLUSTER_ROLE_BINDING,
            &crb.name,
            None,
            ResourceDrawerTarget::ClusterRoleBinding {
                name: crb.name.clone(),
            },
        );
    }
}

fn append_view_items(items: &mut Vec<CommandPaletteItem>) {
    for view in WorkspaceView::ALL {
        let category_label = view
            .category()
            .map(|c| c.label())
            .unwrap_or("Application");
        let label = match view {
            WorkspaceView::Overview => "Cluster Overview".to_string(),
            WorkspaceView::WorkloadsOverview => "Workloads Overview".to_string(),
            WorkspaceView::StorageOverview => "Storage Overview".to_string(),
            WorkspaceView::SecurityOverview => "Security Overview".to_string(),
            _ => view.label().to_string(),
        };
        let mut keywords: Vec<String> = view
            .search_keywords()
            .iter()
            .map(|s| (*s).to_string())
            .collect();
        keywords.push(category_label.to_string());

        items.push(CommandPaletteItem {
            id: SharedString::from(format!("cmd-view-{}", view.id())),
            category: CommandPaletteCategory::View,
            label: SharedString::from(label),
            subtitle: SharedString::from(category_label),
            badge: None,
            keywords,
            icon: view.icon(),
            resource_kind: None,
            shortcut: None,
            is_active: false,
            action: CommandPaletteAction::NavigateView(view),
        });
    }
}

fn append_cluster_items(
    items: &mut Vec<CommandPaletteItem>,
    clusters: &[ClusterInfo],
    active_cluster_id: Option<&str>,
) {
    for cluster in clusters {
        let display_name = cluster
            .alias
            .as_deref()
            .filter(|a| !a.trim().is_empty())
            .unwrap_or(&cluster.name);
        let is_active = active_cluster_id == Some(cluster.id.as_str());
        let subtitle = if is_active {
            "Active cluster".to_string()
        } else {
            cluster.name.clone()
        };
        items.push(CommandPaletteItem {
            id: SharedString::from(format!("cmd-cluster-{}", cluster.id)),
            category: CommandPaletteCategory::Cluster,
            label: SharedString::from(display_name.to_string()),
            subtitle: SharedString::from(subtitle),
            badge: None,
            keywords: vec![
                "cluster".to_string(),
                "context".to_string(),
                cluster.id.clone(),
                cluster.name.clone(),
            ],
            icon: Icon::Server,
            resource_kind: None,
            shortcut: None,
            is_active,
            action: CommandPaletteAction::SwitchCluster(cluster.id.clone()),
        });
    }
}

fn append_namespace_items(
    items: &mut Vec<CommandPaletteItem>,
    resources: &WorkspaceResourcesState,
    active_view: Option<WorkspaceView>,
) {
    let Some(ns_filter) = active_view
        .filter(|view| view.supports_namespace_filter())
        .map(|view| resources.namespaces.view_filter(view))
    else {
        return;
    };

    items.push(CommandPaletteItem {
        id: SharedString::from("cmd-ns-all"),
        category: CommandPaletteCategory::Namespace,
        label: SharedString::from("All Namespaces"),
        subtitle: SharedString::from("Show resources across all namespaces"),
        badge: None,
        keywords: vec!["ns".to_string(), "namespace".to_string(), "all".to_string()],
        icon: Icon::FolderOpen,
        resource_kind: None,
        shortcut: None,
        is_active: ns_filter.is_all_namespaces(),
        action: CommandPaletteAction::SelectAllNamespaces,
    });

    let selected_ns = ns_filter.active_selection();
    for ns in &resources.namespaces.namespaces {
        let is_selected = selected_ns.iter().any(|s| s == &ns.name);
        items.push(CommandPaletteItem {
            id: SharedString::from(format!("cmd-ns-{}", ns.name)),
            category: CommandPaletteCategory::Namespace,
            label: SharedString::from(ns.name.clone()),
            subtitle: SharedString::from(if is_selected {
                "Selected namespace"
            } else {
                "Filter by namespace"
            }),
            badge: None,
            keywords: vec!["ns".to_string(), "namespace".to_string()],
            icon: Icon::FolderOpen,
            resource_kind: None,
            shortcut: None,
            is_active: is_selected,
            action: CommandPaletteAction::ToggleNamespace(ns.name.clone()),
        });
    }
}

fn append_action_items(
    items: &mut Vec<CommandPaletteItem>,
    is_connected: bool,
    has_active_ns_filter: bool,
) {
    let sidebar_shortcut = if cfg!(target_os = "macos") {
        "⌘B"
    } else {
        "Ctrl+B"
    };

    items.push(CommandPaletteItem {
        id: SharedString::from("cmd-action-refresh"),
        category: CommandPaletteCategory::Action,
        label: SharedString::from("Refresh Workspace"),
        subtitle: SharedString::from("Reload active view data"),
        badge: None,
        keywords: vec!["reload".to_string(), "sync".to_string(), "fetch".to_string()],
        icon: Icon::RefreshCw,
        resource_kind: None,
        shortcut: Some("R"),
        is_active: false,
        action: CommandPaletteAction::RefreshWorkspace,
    });
    items.push(CommandPaletteItem {
        id: SharedString::from("cmd-action-toggle-sidebar"),
        category: CommandPaletteCategory::Action,
        label: SharedString::from("Toggle Sidebar"),
        subtitle: SharedString::from("Show or collapse navigation panel"),
        badge: None,
        keywords: vec!["panel".to_string(), "collapse".to_string(), "navigation".to_string()],
        icon: Icon::PanelLeft,
        resource_kind: None,
        shortcut: Some(sidebar_shortcut),
        is_active: false,
        action: CommandPaletteAction::ToggleSidebar,
    });
    let terminal_shortcut = if cfg!(target_os = "macos") {
        "⌘`"
    } else {
        "Ctrl+`"
    };
    items.push(CommandPaletteItem {
        id: SharedString::from("cmd-action-toggle-terminal"),
        category: CommandPaletteCategory::Action,
        label: SharedString::from("Toggle Terminal"),
        subtitle: SharedString::from("Show or hide integrated terminal panel"),
        badge: None,
        keywords: vec![
            "shell".to_string(),
            "console".to_string(),
            "pty".to_string(),
            "terminal".to_string(),
        ],
        icon: Icon::Terminal,
        resource_kind: None,
        shortcut: Some(terminal_shortcut),
        is_active: false,
        action: CommandPaletteAction::ToggleTerminal,
    });
    items.push(CommandPaletteItem {
        id: SharedString::from("cmd-action-new-local-terminal"),
        category: CommandPaletteCategory::Action,
        label: SharedString::from("New Local Terminal"),
        subtitle: SharedString::from("Open a new local OS shell tab"),
        badge: None,
        keywords: vec![
            "shell".to_string(),
            "bash".to_string(),
            "pwsh".to_string(),
            "zsh".to_string(),
            "terminal".to_string(),
        ],
        icon: Icon::Terminal,
        resource_kind: None,
        shortcut: None,
        is_active: false,
        action: CommandPaletteAction::NewLocalTerminal,
    });
    items.push(CommandPaletteItem {
        id: SharedString::from("cmd-action-settings"),
        category: CommandPaletteCategory::Action,
        label: SharedString::from("Open Settings"),
        subtitle: SharedString::from("Appearance, preferences, and cluster config"),
        badge: None,
        keywords: vec!["preferences".to_string(), "theme".to_string(), "config".to_string()],
        icon: Icon::Settings,
        resource_kind: None,
        shortcut: None,
        is_active: false,
        action: CommandPaletteAction::OpenSettings,
    });
    items.push(CommandPaletteItem {
        id: SharedString::from("cmd-action-add-cluster"),
        category: CommandPaletteCategory::Action,
        label: SharedString::from("Add Cluster"),
        subtitle: SharedString::from("Import a kubeconfig context"),
        badge: None,
        keywords: vec!["import".to_string(), "kubeconfig".to_string(), "connect".to_string()],
        icon: Icon::Plus,
        resource_kind: None,
        shortcut: None,
        is_active: false,
        action: CommandPaletteAction::AddCluster,
    });
    if is_connected {
        items.push(CommandPaletteItem {
            id: SharedString::from("cmd-action-disconnect"),
            category: CommandPaletteCategory::Action,
            label: SharedString::from("Disconnect Cluster"),
            subtitle: SharedString::from("Disconnect from the active cluster"),
            badge: None,
            keywords: vec!["logout".to_string(), "close".to_string()],
            icon: Icon::Unplug,
            resource_kind: None,
            shortcut: None,
            is_active: false,
            action: CommandPaletteAction::DisconnectCluster,
        });
    }
    if has_active_ns_filter {
        items.push(CommandPaletteItem {
            id: SharedString::from("cmd-action-clear-ns"),
            category: CommandPaletteCategory::Action,
            label: SharedString::from("Clear Namespace Filter"),
            subtitle: SharedString::from("Reset scope to All Namespaces"),
            badge: None,
            keywords: vec!["reset".to_string(), "namespace".to_string()],
            icon: Icon::FilterX,
            resource_kind: None,
            shortcut: None,
            is_active: false,
            action: CommandPaletteAction::ClearNamespaceFilter,
        });
    }
}

pub fn build_command_palette_items(
    clusters: &[ClusterInfo],
    active_cluster_id: Option<&str>,
    resources: &WorkspaceResourcesState,
    active_view: Option<WorkspaceView>,
) -> Vec<CommandPaletteItem> {
    let mut items = Vec::new();
    let is_connected = active_cluster_id.is_some();
    let has_active_ns_filter = active_view
        .filter(|view| view.supports_namespace_filter())
        .is_some_and(|view| !resources.namespaces.view_filter(view).is_all_namespaces());

    if is_connected {
        append_resource_items(&mut items, resources);
    }
    append_view_items(&mut items);
    append_cluster_items(&mut items, clusters, active_cluster_id);
    if is_connected {
        append_namespace_items(&mut items, resources, active_view);
    }
    append_action_items(&mut items, is_connected, has_active_ns_filter);

    items
}

#[derive(Clone)]
pub struct CommandPaletteCallbacks {
    pub on_execute: CommandPaletteActionCallback,
    pub on_select_category: CommandPaletteCategoryCallback,
}

#[cfg(test)]
#[path = "../../tests/command_palette.rs"]
mod tests;
