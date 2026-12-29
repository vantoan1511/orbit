use std::time::Duration;

use k8s_openapi::api::core::v1::ServiceAccount;
use k8s_openapi::api::rbac::v1::{
    ClusterRole, ClusterRoleBinding, PolicyRule, Role, RoleBinding, RoleRef, Subject,
};
use kube::{
    Client,
    api::{Api, ListParams},
};
use tokio::join;

use crate::kubernetes::models::{
    ClusterRoleBindingInfo, ClusterRoleInfo, RbacBatchSnapshot, RbacPolicyRule, RbacRoleRef,
    RbacSubject, RoleBindingInfo, RoleInfo, ServiceAccountInfo,
};
use crate::kubernetes::namespaces::format_age;
use crate::kubernetes::policies::query_cluster_scoped_if_applicable;

pub const RBAC_FETCH_TIMEOUT: Duration = Duration::from_secs(10);

fn map_policy_rule(rule: &PolicyRule) -> RbacPolicyRule {
    RbacPolicyRule {
        api_groups: rule.api_groups.clone().unwrap_or_default(),
        resources: rule.resources.clone().unwrap_or_default(),
        resource_names: rule.resource_names.clone().unwrap_or_default(),
        non_resource_urls: rule.non_resource_urls.clone().unwrap_or_default(),
        verbs: rule.verbs.clone(),
    }
}

fn map_role_ref(role_ref: &RoleRef) -> RbacRoleRef {
    RbacRoleRef {
        api_group: role_ref.api_group.clone(),
        kind: role_ref.kind.clone(),
        name: role_ref.name.clone(),
    }
}

fn map_subject(subject: &Subject) -> RbacSubject {
    RbacSubject {
        kind: subject.kind.clone(),
        name: subject.name.clone(),
        namespace: subject.namespace.clone(),
        api_group: subject.api_group.clone(),
    }
}

pub fn format_rules_summary(rules: &[RbacPolicyRule]) -> String {
    let Some(first) = rules.first() else {
        return "No rules".to_string();
    };

    let primary = if first.resources.is_empty() && !first.non_resource_urls.is_empty() {
        let urls = first.non_resource_urls.join(", ");
        let verbs = first.verbs.join(", ");
        format!("{urls} ({verbs})")
    } else {
        let groups: Vec<&str> = first
            .api_groups
            .iter()
            .map(|g| if g.is_empty() { "core" } else { g.as_str() })
            .collect();
        let group_str = if groups.is_empty() {
            "core".to_string()
        } else {
            groups.join(",")
        };
        let resources_str = if first.resources.is_empty() {
            "*".to_string()
        } else {
            first.resources.join(", ")
        };
        let verbs_str = first.verbs.join(", ");
        if group_str == "*" && resources_str == "*" {
            format!("*:* ({verbs_str})")
        } else {
            format!("{group_str}: {resources_str} ({verbs_str})")
        }
    };

    if rules.len() > 1 {
        format!("{primary} (+{} more)", rules.len() - 1)
    } else {
        primary
    }
}

pub fn format_subjects_summary(subjects: &[RbacSubject]) -> String {
    if subjects.is_empty() {
        return "0".to_string();
    }

    let mut labels: Vec<&'static str> = Vec::new();
    for subject in subjects {
        let tag = match subject.kind.as_str() {
            "ServiceAccount" => "SA",
            "User" => "User",
            "Group" => "Group",
            _ => "Other",
        };
        if !labels.contains(&tag) {
            labels.push(tag);
        }
    }

    format!("{} ({})", subjects.len(), labels.join(", "))
}

pub fn map_service_account(sa: &ServiceAccount) -> ServiceAccountInfo {
    let meta = &sa.metadata;
    let secrets = sa
        .secrets
        .as_ref()
        .map(|items| {
            items
                .iter()
                .filter_map(|s| s.name.clone())
                .filter(|n| !n.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let image_pull_secrets = sa
        .image_pull_secrets
        .as_ref()
        .map(|items| {
            items
                .iter()
                .map(|s| s.name.clone())
                .filter(|n| !n.is_empty())
                .collect()
        })
        .unwrap_or_default();

    ServiceAccountInfo {
        uid: meta.uid.clone().unwrap_or_default(),
        name: meta.name.clone().unwrap_or_default(),
        namespace: meta
            .namespace
            .clone()
            .unwrap_or_else(|| "default".to_string()),
        secrets,
        image_pull_secrets,
        automount_service_account_token: sa.automount_service_account_token,
        age: format_age(&meta.creation_timestamp),
        labels: meta.labels.clone().unwrap_or_default(),
        annotations: meta.annotations.clone().unwrap_or_default(),
    }
}

pub fn map_role(role: &Role) -> RoleInfo {
    let meta = &role.metadata;
    let rules: Vec<RbacPolicyRule> = role
        .rules
        .as_ref()
        .map(|items| items.iter().map(map_policy_rule).collect())
        .unwrap_or_default();
    let rules_summary = format_rules_summary(&rules);

    RoleInfo {
        uid: meta.uid.clone().unwrap_or_default(),
        name: meta.name.clone().unwrap_or_default(),
        namespace: meta
            .namespace
            .clone()
            .unwrap_or_else(|| "default".to_string()),
        rules,
        rules_summary,
        age: format_age(&meta.creation_timestamp),
        labels: meta.labels.clone().unwrap_or_default(),
        annotations: meta.annotations.clone().unwrap_or_default(),
    }
}

pub fn map_cluster_role(role: &ClusterRole) -> ClusterRoleInfo {
    let meta = &role.metadata;
    let rules: Vec<RbacPolicyRule> = role
        .rules
        .as_ref()
        .map(|items| items.iter().map(map_policy_rule).collect())
        .unwrap_or_default();
    let rules_summary = format_rules_summary(&rules);
    let aggregation_selector_count = role
        .aggregation_rule
        .as_ref()
        .and_then(|agg| agg.cluster_role_selectors.as_ref())
        .map_or(0, Vec::len);

    ClusterRoleInfo {
        uid: meta.uid.clone().unwrap_or_default(),
        name: meta.name.clone().unwrap_or_default(),
        rules,
        rules_summary,
        aggregation_selector_count,
        age: format_age(&meta.creation_timestamp),
        labels: meta.labels.clone().unwrap_or_default(),
        annotations: meta.annotations.clone().unwrap_or_default(),
    }
}

pub fn map_role_binding(binding: &RoleBinding) -> RoleBindingInfo {
    let meta = &binding.metadata;
    let subjects: Vec<RbacSubject> = binding
        .subjects
        .as_ref()
        .map(|items| items.iter().map(map_subject).collect())
        .unwrap_or_default();
    let subjects_summary = format_subjects_summary(&subjects);

    RoleBindingInfo {
        uid: meta.uid.clone().unwrap_or_default(),
        name: meta.name.clone().unwrap_or_default(),
        namespace: meta
            .namespace
            .clone()
            .unwrap_or_else(|| "default".to_string()),
        role_ref: map_role_ref(&binding.role_ref),
        subjects,
        subjects_summary,
        age: format_age(&meta.creation_timestamp),
        labels: meta.labels.clone().unwrap_or_default(),
        annotations: meta.annotations.clone().unwrap_or_default(),
    }
}

pub fn map_cluster_role_binding(binding: &ClusterRoleBinding) -> ClusterRoleBindingInfo {
    let meta = &binding.metadata;
    let subjects: Vec<RbacSubject> = binding
        .subjects
        .as_ref()
        .map(|items| items.iter().map(map_subject).collect())
        .unwrap_or_default();
    let subjects_summary = format_subjects_summary(&subjects);

    ClusterRoleBindingInfo {
        uid: meta.uid.clone().unwrap_or_default(),
        name: meta.name.clone().unwrap_or_default(),
        role_ref: map_role_ref(&binding.role_ref),
        subjects,
        subjects_summary,
        age: format_age(&meta.creation_timestamp),
        labels: meta.labels.clone().unwrap_or_default(),
        annotations: meta.annotations.clone().unwrap_or_default(),
    }
}

pub(crate) fn combine_rbac_batch_results<E: std::fmt::Display>(
    sa_res: Result<Vec<ServiceAccount>, E>,
    role_res: Result<Vec<Role>, E>,
    rb_res: Result<Vec<RoleBinding>, E>,
    cr_res: Option<Result<Vec<ClusterRole>, E>>,
    crb_res: Option<Result<Vec<ClusterRoleBinding>, E>>,
) -> Result<RbacBatchSnapshot, E> {
    let mut snapshot = RbacBatchSnapshot::default();
    let mut any_ok = false;
    let mut first_err: Option<E> = None;

    match sa_res {
        Ok(items) => {
            any_ok = true;
            snapshot.service_accounts = items.iter().map(map_service_account).collect();
        }
        Err(err) => {
            snapshot
                .warnings
                .push(format!("Failed to list ServiceAccounts: {err}"));
            if first_err.is_none() {
                first_err = Some(err);
            }
        }
    }

    match role_res {
        Ok(items) => {
            any_ok = true;
            snapshot.roles = items.iter().map(map_role).collect();
        }
        Err(err) => {
            snapshot
                .warnings
                .push(format!("Failed to list Roles: {err}"));
            if first_err.is_none() {
                first_err = Some(err);
            }
        }
    }

    match rb_res {
        Ok(items) => {
            any_ok = true;
            snapshot.role_bindings = items.iter().map(map_role_binding).collect();
        }
        Err(err) => {
            snapshot
                .warnings
                .push(format!("Failed to list RoleBindings: {err}"));
            if first_err.is_none() {
                first_err = Some(err);
            }
        }
    }

    if let Some(res) = cr_res {
        match res {
            Ok(items) => {
                any_ok = true;
                snapshot.cluster_roles = items.iter().map(map_cluster_role).collect();
            }
            Err(err) => {
                snapshot
                    .warnings
                    .push(format!("Failed to list ClusterRoles: {err}"));
                if first_err.is_none() {
                    first_err = Some(err);
                }
            }
        }
    }

    if let Some(res) = crb_res {
        match res {
            Ok(items) => {
                any_ok = true;
                snapshot.cluster_role_bindings =
                    items.iter().map(map_cluster_role_binding).collect();
            }
            Err(err) => {
                snapshot
                    .warnings
                    .push(format!("Failed to list ClusterRoleBindings: {err}"));
                if first_err.is_none() {
                    first_err = Some(err);
                }
            }
        }
    }

    if any_ok {
        Ok(snapshot)
    } else if let Some(err) = first_err {
        Err(err)
    } else {
        Ok(snapshot)
    }
}

fn format_kube_error(err: kube::Error) -> String {
    match err {
        kube::Error::Api(api_err) => api_err.message,
        other => other.to_string(),
    }
}

pub async fn list_service_accounts(
    client: &Client,
    namespace: Option<String>,
) -> Result<Vec<ServiceAccountInfo>, kube::Error> {
    let api: Api<ServiceAccount> = match namespace.as_deref() {
        Some(ns) => Api::namespaced(client.clone(), ns),
        None => Api::all(client.clone()),
    };
    let list = api.list(&ListParams::default()).await?;
    Ok(list.iter().map(map_service_account).collect())
}

pub async fn fetch_service_accounts(
    client: &Client,
    namespace: Option<String>,
) -> Result<Vec<ServiceAccountInfo>, String> {
    match tokio::time::timeout(RBAC_FETCH_TIMEOUT, list_service_accounts(client, namespace)).await {
        Ok(Ok(list)) => Ok(list),
        Ok(Err(err)) => Err(format_kube_error(err)),
        Err(_) => Err("Timed out fetching service accounts after 10s".to_string()),
    }
}

pub async fn list_roles(
    client: &Client,
    namespace: Option<String>,
) -> Result<Vec<RoleInfo>, kube::Error> {
    let api: Api<Role> = match namespace.as_deref() {
        Some(ns) => Api::namespaced(client.clone(), ns),
        None => Api::all(client.clone()),
    };
    let list = api.list(&ListParams::default()).await?;
    Ok(list.iter().map(map_role).collect())
}

pub async fn fetch_roles(
    client: &Client,
    namespace: Option<String>,
) -> Result<Vec<RoleInfo>, String> {
    match tokio::time::timeout(RBAC_FETCH_TIMEOUT, list_roles(client, namespace)).await {
        Ok(Ok(list)) => Ok(list),
        Ok(Err(err)) => Err(format_kube_error(err)),
        Err(_) => Err("Timed out fetching roles after 10s".to_string()),
    }
}

pub async fn list_role_bindings(
    client: &Client,
    namespace: Option<String>,
) -> Result<Vec<RoleBindingInfo>, kube::Error> {
    let api: Api<RoleBinding> = match namespace.as_deref() {
        Some(ns) => Api::namespaced(client.clone(), ns),
        None => Api::all(client.clone()),
    };
    let list = api.list(&ListParams::default()).await?;
    Ok(list.iter().map(map_role_binding).collect())
}

pub async fn fetch_role_bindings(
    client: &Client,
    namespace: Option<String>,
) -> Result<Vec<RoleBindingInfo>, String> {
    match tokio::time::timeout(RBAC_FETCH_TIMEOUT, list_role_bindings(client, namespace)).await {
        Ok(Ok(list)) => Ok(list),
        Ok(Err(err)) => Err(format_kube_error(err)),
        Err(_) => Err("Timed out fetching role bindings after 10s".to_string()),
    }
}

pub async fn list_cluster_roles(client: &Client) -> Result<Vec<ClusterRoleInfo>, kube::Error> {
    let api: Api<ClusterRole> = Api::all(client.clone());
    let list = api.list(&ListParams::default()).await?;
    Ok(list.iter().map(map_cluster_role).collect())
}

pub async fn fetch_cluster_roles(client: &Client) -> Result<Vec<ClusterRoleInfo>, String> {
    match tokio::time::timeout(RBAC_FETCH_TIMEOUT, list_cluster_roles(client)).await {
        Ok(Ok(list)) => Ok(list),
        Ok(Err(err)) => Err(format_kube_error(err)),
        Err(_) => Err("Timed out fetching cluster roles after 10s".to_string()),
    }
}

pub async fn list_cluster_role_bindings(
    client: &Client,
) -> Result<Vec<ClusterRoleBindingInfo>, kube::Error> {
    let api: Api<ClusterRoleBinding> = Api::all(client.clone());
    let list = api.list(&ListParams::default()).await?;
    Ok(list.iter().map(map_cluster_role_binding).collect())
}

pub async fn fetch_cluster_role_bindings(
    client: &Client,
) -> Result<Vec<ClusterRoleBindingInfo>, String> {
    match tokio::time::timeout(RBAC_FETCH_TIMEOUT, list_cluster_role_bindings(client)).await {
        Ok(Ok(list)) => Ok(list),
        Ok(Err(err)) => Err(format_kube_error(err)),
        Err(_) => Err("Timed out fetching cluster role bindings after 10s".to_string()),
    }
}

pub async fn list_rbac_batch(
    client: &Client,
    namespace: Option<String>,
) -> Result<RbacBatchSnapshot, kube::Error> {
    let is_cluster = namespace.is_none();
    let sa_api: Api<ServiceAccount> = match namespace.as_deref() {
        Some(ns) => Api::namespaced(client.clone(), ns),
        None => Api::all(client.clone()),
    };
    let role_api: Api<Role> = match namespace.as_deref() {
        Some(ns) => Api::namespaced(client.clone(), ns),
        None => Api::all(client.clone()),
    };
    let rb_api: Api<RoleBinding> = match namespace.as_deref() {
        Some(ns) => Api::namespaced(client.clone(), ns),
        None => Api::all(client.clone()),
    };
    let cr_api: Api<ClusterRole> = Api::all(client.clone());
    let crb_api: Api<ClusterRoleBinding> = Api::all(client.clone());

    let (sa_res, role_res, rb_res, cr_res, crb_res) = join!(
        async { sa_api.list(&ListParams::default()).await.map(|l| l.items) },
        async { role_api.list(&ListParams::default()).await.map(|l| l.items) },
        async { rb_api.list(&ListParams::default()).await.map(|l| l.items) },
        query_cluster_scoped_if_applicable(is_cluster, || async {
            cr_api.list(&ListParams::default()).await.map(|l| l.items)
        }),
        query_cluster_scoped_if_applicable(is_cluster, || async {
            crb_api.list(&ListParams::default()).await.map(|l| l.items)
        }),
    );

    combine_rbac_batch_results(sa_res, role_res, rb_res, cr_res, crb_res)
}

pub async fn fetch_rbac_batch(
    client: &Client,
    namespace: Option<String>,
) -> Result<RbacBatchSnapshot, String> {
    match tokio::time::timeout(RBAC_FETCH_TIMEOUT, list_rbac_batch(client, namespace)).await {
        Ok(Ok(snapshot)) => Ok(snapshot),
        Ok(Err(err)) => Err(format_kube_error(err)),
        Err(_) => Err("Timed out fetching RBAC resources after 10s".to_string()),
    }
}

#[cfg(test)]
#[path = "../tests/rbac.rs"]
mod tests;
