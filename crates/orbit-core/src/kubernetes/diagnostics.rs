use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use k8s_openapi::api::apps::v1::{DaemonSet, Deployment, ReplicaSet, StatefulSet};
use k8s_openapi::api::batch::v1::{CronJob, Job};
use k8s_openapi::api::core::v1::{ContainerStatus, Pod, PodSpec, Service};
use k8s_openapi::api::networking::v1::Ingress;
use k8s_openapi::apimachinery::pkg::apis::meta::v1::OwnerReference;
use kube::api::{Api, ListParams};
use kube::Client;
use serde::{Deserialize, Serialize};

use crate::kubernetes::events::fetch_resource_events;
use crate::kubernetes::models::EventInfo;
use crate::kubernetes::namespaces::format_age;

pub const DIAGNOSTICS_FETCH_TIMEOUT: Duration = Duration::from_secs(10);
pub const MAX_RELATED_POD_CHIPS: usize = 12;
pub const MAX_RECENT_WARNING_EVENTS: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DiagnosticSeverity {
    Critical,
    Warning,
    Info,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContainerDiagnostic {
    pub name: String,
    pub is_init: bool,
    pub ready: bool,
    pub started: Option<bool>,
    pub restart_count: i32,
    pub current_state: String,
    pub waiting_reason: Option<String>,
    pub waiting_message: Option<String>,
    pub current_termination_reason: Option<String>,
    pub current_exit_code: Option<i32>,
    pub last_termination_reason: Option<String>,
    pub last_exit_code: Option<i32>,
    pub last_signal: Option<i32>,
    pub last_termination_message: Option<String>,
    pub last_finished_age: Option<String>,
    pub has_previous_logs: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeFailure {
    pub probe_type: String,
    pub container_name: Option<String>,
    pub message: String,
    pub count: i32,
    pub last_seen_age: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PodConditionIssue {
    pub condition_type: String,
    pub status: String,
    pub reason: Option<String>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PodDiagnostics {
    pub is_unhealthy_or_restarted: bool,
    pub severity: DiagnosticSeverity,
    pub headline: String,
    pub containers: Vec<ContainerDiagnostic>,
    pub failing_probes: Vec<ProbeFailure>,
    pub condition_issues: Vec<PodConditionIssue>,
    pub recent_warnings: Vec<EventInfo>,
    pub total_warning_count: usize,
    pub primary_previous_logs_container: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RelationshipGroup {
    Upstream,
    Ownership,
    Targets,
    ConfigAndStorage,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelatedResourceRef {
    pub kind: String,
    pub name: String,
    pub namespace: Option<String>,
    pub group: RelationshipGroup,
    pub role_hint: Option<String>,
    pub status: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceContextSnapshot {
    pub kind: String,
    pub namespace: String,
    pub name: String,
    pub diagnostics: Option<PodDiagnostics>,
    pub relationships: Vec<RelatedResourceRef>,
    /// Count of additional matching Pods omitted when capped at `MAX_RELATED_POD_CHIPS`.
    pub truncated_pod_count: usize,
    pub partial_warnings: Vec<String>,
}

fn is_critical_reason(reason: &str) -> bool {
    matches!(
        reason,
        "OOMKilled"
            | "CrashLoopBackOff"
            | "ImagePullBackOff"
            | "ErrImagePull"
            | "CreateContainerConfigError"
            | "CreateContainerError"
            | "RunContainerError"
            | "InvalidImageName"
    )
}

fn is_transient_waiting_reason(reason: &str) -> bool {
    matches!(reason, "ContainerCreating" | "PodInitializing")
}

fn map_container_status(cs: &ContainerStatus, is_init: bool) -> ContainerDiagnostic {
    let mut current_state = "Unknown".to_string();
    let mut waiting_reason = None;
    let mut waiting_message = None;
    let mut current_termination_reason = None;
    let mut current_exit_code = None;

    if let Some(state) = &cs.state {
        if state.running.is_some() {
            current_state = "Running".to_string();
        } else if let Some(waiting) = &state.waiting {
            let reason = waiting
                .reason
                .as_deref()
                .filter(|r| !r.is_empty())
                .map(ToOwned::to_owned);
            current_state = reason.clone().unwrap_or_else(|| "Waiting".to_string());
            waiting_reason = reason;
            waiting_message = waiting
                .message
                .as_deref()
                .map(str::trim)
                .filter(|m| !m.is_empty())
                .map(ToOwned::to_owned);
        } else if let Some(term) = &state.terminated {
            let reason = term
                .reason
                .as_deref()
                .filter(|r| !r.is_empty())
                .map(ToOwned::to_owned);
            current_state = match reason.as_deref() {
                Some(r) => format!("Terminated ({r})"),
                None => "Terminated".to_string(),
            };
            current_termination_reason = reason;
            current_exit_code = Some(term.exit_code);
        }
    }

    let last_term = cs.last_state.as_ref().and_then(|s| s.terminated.as_ref());
    let last_termination_reason = last_term
        .and_then(|t| t.reason.as_deref())
        .filter(|r| !r.is_empty())
        .map(ToOwned::to_owned);
    let last_exit_code = last_term.map(|t| t.exit_code);
    let last_signal = last_term.and_then(|t| t.signal);
    let last_termination_message = last_term
        .and_then(|t| t.message.as_deref())
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .map(ToOwned::to_owned);
    let last_finished_age = last_term
        .filter(|t| t.finished_at.is_some())
        .map(|t| format_age(&t.finished_at));

    let has_previous_logs = cs.restart_count > 0 || last_term.is_some();

    ContainerDiagnostic {
        name: cs.name.clone(),
        is_init,
        ready: cs.ready,
        started: cs.started,
        restart_count: cs.restart_count,
        current_state,
        waiting_reason,
        waiting_message,
        current_termination_reason,
        current_exit_code,
        last_termination_reason,
        last_exit_code,
        last_signal,
        last_termination_message,
        last_finished_age,
        has_previous_logs,
    }
}

fn container_is_critical(c: &ContainerDiagnostic) -> bool {
    c.waiting_reason
        .as_deref()
        .is_some_and(is_critical_reason)
        || c.current_termination_reason
            .as_deref()
            .is_some_and(is_critical_reason)
        || c.last_termination_reason
            .as_deref()
            .is_some_and(is_critical_reason)
        || c.current_exit_code.is_some_and(|code| code != 0)
        || (c.last_exit_code.is_some_and(|code| code != 0) && (!c.ready || c.restart_count > 0))
}

fn container_is_unhealthy_or_restarted(c: &ContainerDiagnostic, pod_succeeded: bool) -> bool {
    if c.restart_count > 0 || c.last_termination_reason.is_some() || c.last_exit_code.is_some() {
        return true;
    }
    if let Some(reason) = c.waiting_reason.as_deref()
        && !is_transient_waiting_reason(reason)
    {
        return true;
    }
    if let Some(code) = c.current_exit_code
        && code != 0
    {
        return true;
    }
    if let Some(reason) = c.current_termination_reason.as_deref()
        && reason != "Completed"
    {
        return true;
    }
    !pod_succeeded && !c.ready
}

fn parse_probe_failure(ev: &EventInfo) -> Option<ProbeFailure> {
    if !ev.r#type.eq_ignore_ascii_case("Warning") {
        return None;
    }
    let msg_lower = ev.message.to_ascii_lowercase();
    let is_probe_event =
        ev.reason.eq_ignore_ascii_case("Unhealthy") || msg_lower.contains("probe failed");
    if !is_probe_event {
        return None;
    }
    let probe_type = if msg_lower.contains("liveness probe") {
        "Liveness"
    } else if msg_lower.contains("readiness probe") {
        "Readiness"
    } else if msg_lower.contains("startup probe") {
        "Startup"
    } else {
        "Probe"
    };
    Some(ProbeFailure {
        probe_type: probe_type.to_string(),
        container_name: None,
        message: ev.message.clone(),
        count: ev.count,
        last_seen_age: ev.time.clone(),
    })
}

fn build_headline(
    containers: &[ContainerDiagnostic],
    failing_probes: &[ProbeFailure],
    condition_issues: &[PodConditionIssue],
    phase: &str,
    is_unhealthy_or_restarted: bool,
) -> String {
    if !is_unhealthy_or_restarted {
        return "Healthy".to_string();
    }
    if let Some(c) = containers.iter().find(|c| container_is_critical(c)) {
        if let Some(wait) = c.waiting_reason.as_deref() {
            if let Some(last) = c.last_termination_reason.as_deref() {
                return match c.last_exit_code {
                    Some(code) => format!("{}: {wait} ({last}, Exit {code})", c.name),
                    None => format!("{}: {wait} ({last})", c.name),
                };
            }
            return format!("{}: {wait}", c.name);
        }
        if let Some(term) = c.current_termination_reason.as_deref() {
            return match c.current_exit_code {
                Some(code) => format!("{}: {term} (Exit {code})", c.name),
                None => format!("{}: {term}", c.name),
            };
        }
        if let Some(last) = c.last_termination_reason.as_deref() {
            return match c.last_exit_code {
                Some(code) => format!("{}: last {last} (Exit {code})", c.name),
                None => format!("{}: last {last}", c.name),
            };
        }
    }
    if let Some(probe) = failing_probes.first() {
        return format!("{} probe failing", probe.probe_type);
    }
    if let Some(cond) = condition_issues.first() {
        return match cond.reason.as_deref() {
            Some(reason) => format!("{}={} ({reason})", cond.condition_type, cond.status),
            None => format!("{}={}", cond.condition_type, cond.status),
        };
    }
    if let Some(c) = containers.iter().find(|c| c.restart_count > 0) {
        return format!("{}: restarted ({} restarts)", c.name, c.restart_count);
    }
    if phase.eq_ignore_ascii_case("Failed") || phase.eq_ignore_ascii_case("Unknown") {
        return format!("Pod phase: {phase}");
    }
    "Pod needs attention".to_string()
}

pub fn extract_pod_diagnostics(pod: &Pod, events: &[EventInfo]) -> PodDiagnostics {
    let phase = pod
        .status
        .as_ref()
        .and_then(|s| s.phase.as_deref())
        .unwrap_or("Unknown");
    let pod_succeeded = phase.eq_ignore_ascii_case("Succeeded");

    let mut containers = Vec::new();
    if let Some(status) = &pod.status {
        if let Some(init_statuses) = &status.init_container_statuses {
            for cs in init_statuses {
                containers.push(map_container_status(cs, true));
            }
        }
        if let Some(app_statuses) = &status.container_statuses {
            for cs in app_statuses {
                containers.push(map_container_status(cs, false));
            }
        }
    }

    let mut condition_issues = Vec::new();
    if let Some(conditions) = pod.status.as_ref().and_then(|s| s.conditions.as_ref()) {
        for cond in conditions {
            if pod_succeeded {
                continue;
            }
            let is_core = matches!(
                cond.type_.as_str(),
                "Ready"
                    | "Initialized"
                    | "ContainersReady"
                    | "PodScheduled"
                    | "PodReadyToStartContainers"
            );
            let is_bad = if is_core {
                cond.status != "True"
            } else {
                cond.status == "False"
            };
            if is_bad {
                condition_issues.push(PodConditionIssue {
                    condition_type: cond.type_.clone(),
                    status: cond.status.clone(),
                    reason: cond.reason.clone().filter(|r| !r.is_empty()),
                    message: cond.message.clone().filter(|m| !m.is_empty()),
                });
            }
        }
    }

    let all_warnings: Vec<&EventInfo> = events
        .iter()
        .filter(|e| e.r#type.eq_ignore_ascii_case("Warning"))
        .collect();
    let total_warning_count = all_warnings.len();
    let recent_warnings: Vec<EventInfo> = all_warnings
        .iter()
        .take(MAX_RECENT_WARNING_EVENTS)
        .map(|e| (*e).clone())
        .collect();
    let failing_probes: Vec<ProbeFailure> = all_warnings
        .iter()
        .filter_map(|e| parse_probe_failure(e))
        .collect();

    let primary_previous_logs_container = containers
        .iter()
        .find(|c| !c.is_init && c.has_previous_logs && container_is_critical(c))
        .or_else(|| containers.iter().find(|c| !c.is_init && c.has_previous_logs))
        .or_else(|| containers.iter().find(|c| c.is_init && c.has_previous_logs))
        .map(|c| c.name.clone());

    let any_container_issue = containers
        .iter()
        .any(|c| container_is_unhealthy_or_restarted(c, pod_succeeded));
    let phase_issue =
        phase.eq_ignore_ascii_case("Failed") || phase.eq_ignore_ascii_case("Unknown");
    let is_unhealthy_or_restarted = any_container_issue
        || phase_issue
        || !failing_probes.is_empty()
        || !condition_issues.is_empty();

    let severity = if phase.eq_ignore_ascii_case("Failed")
        || containers.iter().any(container_is_critical)
    {
        DiagnosticSeverity::Critical
    } else if is_unhealthy_or_restarted {
        DiagnosticSeverity::Warning
    } else {
        DiagnosticSeverity::Info
    };

    let headline = build_headline(
        &containers,
        &failing_probes,
        &condition_issues,
        phase,
        is_unhealthy_or_restarted,
    );

    PodDiagnostics {
        is_unhealthy_or_restarted,
        severity,
        headline,
        containers,
        failing_probes,
        condition_issues,
        recent_warnings,
        total_warning_count,
        primary_previous_logs_container,
    }
}

pub fn extract_pod_template_config_storage_refs(
    spec: &PodSpec,
    namespace: &str,
) -> Vec<RelatedResourceRef> {
    let mut refs: BTreeMap<(String, String), BTreeSet<&'static str>> = BTreeMap::new();

    let mut insert = |kind: &str, name: &str, role: &'static str| {
        if !name.is_empty() {
            refs.entry((kind.to_string(), name.to_string()))
                .or_default()
                .insert(role);
        }
    };

    if let Some(volumes) = &spec.volumes {
        for vol in volumes {
            if let Some(cm) = &vol.config_map {
                insert("ConfigMap", &cm.name, "volume");
            }
            if let Some(sec) = &vol.secret
                && let Some(name) = sec.secret_name.as_deref()
            {
                insert("Secret", name, "volume");
            }
            if let Some(pvc) = &vol.persistent_volume_claim {
                insert("PersistentVolumeClaim", &pvc.claim_name, "volume");
            }
            if let Some(proj) = &vol.projected
                && let Some(sources) = &proj.sources
            {
                for source in sources {
                    if let Some(cm) = &source.config_map {
                        insert("ConfigMap", &cm.name, "projected");
                    }
                    if let Some(sec) = &source.secret {
                        insert("Secret", &sec.name, "projected");
                    }
                }
            }
        }
    }

    let mut scan_containers = |containers: &[k8s_openapi::api::core::v1::Container]| {
        for c in containers {
            if let Some(envs) = &c.env {
                for env in envs {
                    if let Some(vf) = &env.value_from {
                        if let Some(cm) = &vf.config_map_key_ref {
                            insert("ConfigMap", &cm.name, "env");
                        }
                        if let Some(sec) = &vf.secret_key_ref {
                            insert("Secret", &sec.name, "env");
                        }
                    }
                }
            }
            if let Some(env_from) = &c.env_from {
                for ef in env_from {
                    if let Some(cm) = &ef.config_map_ref {
                        insert("ConfigMap", &cm.name, "envFrom");
                    }
                    if let Some(sec) = &ef.secret_ref {
                        insert("Secret", &sec.name, "envFrom");
                    }
                }
            }
        }
    };

    scan_containers(&spec.containers);
    if let Some(init_containers) = &spec.init_containers {
        scan_containers(init_containers);
    }

    if let Some(pull_secrets) = &spec.image_pull_secrets {
        for ips in pull_secrets {
            insert("Secret", &ips.name, "imagePullSecret");
        }
    }

    let ns = if namespace.is_empty() {
        None
    } else {
        Some(namespace.to_string())
    };

    refs.into_iter()
        .map(|((kind, name), roles)| RelatedResourceRef {
            kind,
            name,
            namespace: ns.clone(),
            group: RelationshipGroup::ConfigAndStorage,
            role_hint: if roles.is_empty() {
                None
            } else {
                Some(roles.into_iter().collect::<Vec<_>>().join(", "))
            },
            status: None,
        })
        .collect()
}

pub fn extract_pod_config_storage_refs(pod: &Pod) -> Vec<RelatedResourceRef> {
    let Some(spec) = &pod.spec else {
        return Vec::new();
    };
    let ns = pod.metadata.namespace.as_deref().unwrap_or("");
    extract_pod_template_config_storage_refs(spec, ns)
}

#[derive(Debug, Default)]
pub struct NamespaceGraphContext<'a> {
    pub pods: &'a [Pod],
    pub replicasets: &'a [ReplicaSet],
    pub deployments: &'a [Deployment],
    pub statefulsets: &'a [StatefulSet],
    pub daemonsets: &'a [DaemonSet],
    pub jobs: &'a [Job],
    pub cronjobs: &'a [CronJob],
    pub services: &'a [Service],
    pub ingresses: &'a [Ingress],
}

fn selector_matches_labels(
    selector: &BTreeMap<String, String>,
    labels: &BTreeMap<String, String>,
) -> bool {
    if selector.is_empty() {
        return false;
    }
    selector.iter().all(|(k, v)| labels.get(k) == Some(v))
}

fn pod_status_label(pod: &Pod) -> String {
    if let Some(statuses) = pod
        .status
        .as_ref()
        .and_then(|s| s.container_statuses.as_ref())
    {
        for cs in statuses {
            if let Some(waiting) = cs.state.as_ref().and_then(|s| s.waiting.as_ref())
                && let Some(reason) = waiting.reason.as_deref()
                && !reason.is_empty()
            {
                return reason.to_string();
            }
            if let Some(term) = cs.state.as_ref().and_then(|s| s.terminated.as_ref())
                && term.exit_code != 0
            {
                return term
                    .reason
                    .clone()
                    .unwrap_or_else(|| "Error".to_string());
            }
        }
    }
    pod.status
        .as_ref()
        .and_then(|s| s.phase.clone())
        .unwrap_or_else(|| "Unknown".to_string())
}

fn is_pod_unhealthy(pod: &Pod) -> bool {
    let phase = pod
        .status
        .as_ref()
        .and_then(|s| s.phase.as_deref())
        .unwrap_or("Unknown");
    if phase.eq_ignore_ascii_case("Failed") || phase.eq_ignore_ascii_case("Unknown") {
        return true;
    }
    let pod_succeeded = phase.eq_ignore_ascii_case("Succeeded");
    let Some(status) = pod.status.as_ref() else {
        return false;
    };
    let check_statuses = |statuses: &Option<Vec<ContainerStatus>>, is_init: bool| {
        statuses.as_ref().is_some_and(|list| {
            list.iter().any(|cs| {
                let diag = map_container_status(cs, is_init);
                container_is_unhealthy_or_restarted(&diag, pod_succeeded)
            })
        })
    };
    check_statuses(&status.init_container_statuses, true)
        || check_statuses(&status.container_statuses, false)
}

fn collect_sorted_capped_pods(
    matching: Vec<&Pod>,
    namespace: &str,
    role_hint: Option<&str>,
) -> (Vec<RelatedResourceRef>, usize) {
    let mut sorted = matching;
    sorted.sort_by(|a, b| {
        let a_unhealthy = is_pod_unhealthy(a);
        let b_unhealthy = is_pod_unhealthy(b);
        b_unhealthy.cmp(&a_unhealthy).then_with(|| {
            a.metadata
                .name
                .as_deref()
                .unwrap_or("")
                .cmp(b.metadata.name.as_deref().unwrap_or(""))
        })
    });
    let total = sorted.len();
    let truncated = total.saturating_sub(MAX_RELATED_POD_CHIPS);
    let ns = if namespace.is_empty() {
        None
    } else {
        Some(namespace.to_string())
    };
    let refs = sorted
        .into_iter()
        .take(MAX_RELATED_POD_CHIPS)
        .filter_map(|p| {
            let name = p.metadata.name.as_deref().filter(|n| !n.is_empty())?;
            Some(RelatedResourceRef {
                kind: "Pod".to_string(),
                name: name.to_string(),
                namespace: p.metadata.namespace.clone().or_else(|| ns.clone()),
                group: RelationshipGroup::Targets,
                role_hint: role_hint.map(ToOwned::to_owned),
                status: Some(pod_status_label(p)),
            })
        })
        .collect();
    (refs, truncated)
}

fn find_owner_refs<'a>(
    kind: &str,
    name: &str,
    ctx: &'a NamespaceGraphContext<'a>,
) -> Option<&'a Vec<OwnerReference>> {
    match kind {
        "ReplicaSet" => ctx
            .replicasets
            .iter()
            .find(|rs| rs.metadata.name.as_deref() == Some(name))
            .and_then(|rs| rs.metadata.owner_references.as_ref()),
        "Deployment" => ctx
            .deployments
            .iter()
            .find(|d| d.metadata.name.as_deref() == Some(name))
            .and_then(|d| d.metadata.owner_references.as_ref()),
        "StatefulSet" => ctx
            .statefulsets
            .iter()
            .find(|s| s.metadata.name.as_deref() == Some(name))
            .and_then(|s| s.metadata.owner_references.as_ref()),
        "DaemonSet" => ctx
            .daemonsets
            .iter()
            .find(|d| d.metadata.name.as_deref() == Some(name))
            .and_then(|d| d.metadata.owner_references.as_ref()),
        "Job" => ctx
            .jobs
            .iter()
            .find(|j| j.metadata.name.as_deref() == Some(name))
            .and_then(|j| j.metadata.owner_references.as_ref()),
        "CronJob" => ctx
            .cronjobs
            .iter()
            .find(|cj| cj.metadata.name.as_deref() == Some(name))
            .and_then(|cj| cj.metadata.owner_references.as_ref()),
        _ => None,
    }
}

fn walk_ownership_chain(
    initial_owners: Option<&Vec<OwnerReference>>,
    namespace: &str,
    ctx: &NamespaceGraphContext<'_>,
) -> Vec<RelatedResourceRef> {
    let mut chain = Vec::new();
    let mut seen = BTreeSet::new();
    let mut current = initial_owners;
    let ns = if namespace.is_empty() {
        None
    } else {
        Some(namespace.to_string())
    };

    for _ in 0..4 {
        let Some(owner) = current.and_then(|owners| {
            owners
                .iter()
                .find(|o| o.controller == Some(true))
                .or_else(|| owners.first())
        }) else {
            break;
        };
        if owner.kind.is_empty() || owner.name.is_empty() {
            break;
        }
        let key = (owner.kind.clone(), owner.name.clone());
        if !seen.insert(key) {
            break;
        }
        chain.push(RelatedResourceRef {
            kind: owner.kind.clone(),
            name: owner.name.clone(),
            namespace: ns.clone(),
            group: RelationshipGroup::Ownership,
            role_hint: Some("owner".to_string()),
            status: None,
        });
        current = find_owner_refs(&owner.kind, &owner.name, ctx);
    }

    chain.reverse();
    chain
}

fn ingress_targets_service(ing: &Ingress, svc_name: &str) -> bool {
    let Some(spec) = &ing.spec else {
        return false;
    };
    if let Some(backend) = &spec.default_backend
        && let Some(svc) = &backend.service
        && svc.name == svc_name
    {
        return true;
    }
    if let Some(rules) = &spec.rules {
        for rule in rules {
            if let Some(http) = &rule.http {
                for path in &http.paths {
                    if let Some(svc) = &path.backend.service
                        && svc.name == svc_name
                    {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn collect_upstream_ingresses_for_services(
    service_names: &BTreeSet<String>,
    namespace: &str,
    ingresses: &[Ingress],
) -> Vec<RelatedResourceRef> {
    let ns = if namespace.is_empty() {
        None
    } else {
        Some(namespace.to_string())
    };
    let mut matched = BTreeSet::new();
    for ing in ingresses {
        let Some(ing_name) = ing.metadata.name.as_deref().filter(|n| !n.is_empty()) else {
            continue;
        };
        if service_names.iter().any(|svc| ingress_targets_service(ing, svc)) {
            matched.insert(ing_name.to_string());
        }
    }
    matched
        .into_iter()
        .map(|name| RelatedResourceRef {
            kind: "Ingress".to_string(),
            name,
            namespace: ns.clone(),
            group: RelationshipGroup::Upstream,
            role_hint: None,
            status: None,
        })
        .collect()
}

pub fn resolve_relationships_for_pod(
    pod: &Pod,
    ctx: &NamespaceGraphContext<'_>,
) -> (Vec<RelatedResourceRef>, usize) {
    let ns = pod.metadata.namespace.as_deref().unwrap_or("");
    let ns_opt = if ns.is_empty() {
        None
    } else {
        Some(ns.to_string())
    };
    let pod_labels = pod.metadata.labels.clone().unwrap_or_default();

    let mut matched_services = Vec::new();
    let mut service_names = BTreeSet::new();
    for svc in ctx.services {
        let Some(selector) = svc.spec.as_ref().and_then(|s| s.selector.as_ref()) else {
            continue;
        };
        if selector_matches_labels(selector, &pod_labels)
            && let Some(svc_name) = svc.metadata.name.as_deref().filter(|n| !n.is_empty())
        {
            service_names.insert(svc_name.to_string());
            matched_services.push(RelatedResourceRef {
                kind: "Service".to_string(),
                name: svc_name.to_string(),
                namespace: ns_opt.clone(),
                group: RelationshipGroup::Upstream,
                role_hint: None,
                status: svc.spec.as_ref().and_then(|s| s.type_.clone()),
            });
        }
    }
    matched_services.sort_by(|a, b| a.name.cmp(&b.name));

    let mut rels = collect_upstream_ingresses_for_services(&service_names, ns, ctx.ingresses);
    rels.extend(matched_services);
    rels.extend(walk_ownership_chain(
        pod.metadata.owner_references.as_ref(),
        ns,
        ctx,
    ));
    rels.extend(extract_pod_config_storage_refs(pod));
    (rels, 0)
}

pub fn resolve_relationships_for_service(
    svc: &Service,
    ctx: &NamespaceGraphContext<'_>,
) -> (Vec<RelatedResourceRef>, usize) {
    let ns = svc.metadata.namespace.as_deref().unwrap_or("");
    let svc_name = svc.metadata.name.as_deref().unwrap_or("");
    let mut service_names = BTreeSet::new();
    if !svc_name.is_empty() {
        service_names.insert(svc_name.to_string());
    }
    let mut rels = collect_upstream_ingresses_for_services(&service_names, ns, ctx.ingresses);

    let selector = svc.spec.as_ref().and_then(|s| s.selector.as_ref());
    let matching_pods: Vec<&Pod> = match selector {
        Some(sel) if !sel.is_empty() => ctx
            .pods
            .iter()
            .filter(|p| {
                p.metadata
                    .labels
                    .as_ref()
                    .is_some_and(|labels| selector_matches_labels(sel, labels))
            })
            .collect(),
        _ => Vec::new(),
    };

    let (pod_refs, truncated) = collect_sorted_capped_pods(matching_pods, ns, Some("endpoint"));
    rels.extend(pod_refs);
    (rels, truncated)
}

pub fn resolve_relationships_for_ingress(
    ing: &Ingress,
    ctx: &NamespaceGraphContext<'_>,
) -> Vec<RelatedResourceRef> {
    let ns = ing.metadata.namespace.as_deref().unwrap_or("");
    let ns_opt = if ns.is_empty() {
        None
    } else {
        Some(ns.to_string())
    };
    let mut rels = Vec::new();
    let Some(spec) = &ing.spec else {
        return rels;
    };

    let mut backends: BTreeMap<String, &'static str> = BTreeMap::new();
    if let Some(def) = &spec.default_backend
        && let Some(svc) = &def.service
        && !svc.name.is_empty()
    {
        backends.insert(svc.name.clone(), "defaultBackend");
    }
    if let Some(rules) = &spec.rules {
        for rule in rules {
            if let Some(http) = &rule.http {
                for path in &http.paths {
                    if let Some(svc) = &path.backend.service
                        && !svc.name.is_empty()
                    {
                        backends.entry(svc.name.clone()).or_insert("backend");
                    }
                }
            }
        }
    }
    for (svc_name, role) in backends {
        let svc_type = ctx
            .services
            .iter()
            .find(|s| s.metadata.name.as_deref() == Some(svc_name.as_str()))
            .and_then(|s| s.spec.as_ref())
            .and_then(|s| s.type_.clone());
        rels.push(RelatedResourceRef {
            kind: "Service".to_string(),
            name: svc_name,
            namespace: ns_opt.clone(),
            group: RelationshipGroup::Targets,
            role_hint: Some(role.to_string()),
            status: svc_type,
        });
    }

    if let Some(tls_list) = &spec.tls {
        let mut tls_secrets = BTreeSet::new();
        for tls in tls_list {
            if let Some(sec_name) = tls.secret_name.as_deref().filter(|n| !n.is_empty()) {
                tls_secrets.insert(sec_name.to_string());
            }
        }
        for name in tls_secrets {
            rels.push(RelatedResourceRef {
                kind: "Secret".to_string(),
                name,
                namespace: ns_opt.clone(),
                group: RelationshipGroup::ConfigAndStorage,
                role_hint: Some("tls".to_string()),
                status: None,
            });
        }
    }

    rels
}

pub fn resolve_relationships_for_workload(
    kind: &str,
    namespace: &str,
    name: &str,
    ctx: &NamespaceGraphContext<'_>,
) -> (Vec<RelatedResourceRef>, usize) {
    let ns_opt = if namespace.is_empty() {
        None
    } else {
        Some(namespace.to_string())
    };
    let mut rels = Vec::new();
    let mut truncated = 0;

    let owners = find_owner_refs(kind, name, ctx);
    rels.extend(walk_ownership_chain(owners, namespace, ctx));

    let template_spec: Option<&PodSpec> = match kind {
        "Deployment" => ctx
            .deployments
            .iter()
            .find(|d| d.metadata.name.as_deref() == Some(name))
            .and_then(|d| d.spec.as_ref())
            .and_then(|s| s.template.spec.as_ref()),
        "ReplicaSet" => ctx
            .replicasets
            .iter()
            .find(|r| r.metadata.name.as_deref() == Some(name))
            .and_then(|r| r.spec.as_ref())
            .and_then(|s| s.template.as_ref())
            .and_then(|t| t.spec.as_ref()),
        "StatefulSet" => ctx
            .statefulsets
            .iter()
            .find(|s| s.metadata.name.as_deref() == Some(name))
            .and_then(|s| s.spec.as_ref())
            .and_then(|s| s.template.spec.as_ref()),
        "DaemonSet" => ctx
            .daemonsets
            .iter()
            .find(|d| d.metadata.name.as_deref() == Some(name))
            .and_then(|d| d.spec.as_ref())
            .and_then(|s| s.template.spec.as_ref()),
        "Job" => ctx
            .jobs
            .iter()
            .find(|j| j.metadata.name.as_deref() == Some(name))
            .and_then(|j| j.spec.as_ref())
            .and_then(|s| s.template.spec.as_ref()),
        "CronJob" => ctx
            .cronjobs
            .iter()
            .find(|c| c.metadata.name.as_deref() == Some(name))
            .and_then(|c| c.spec.as_ref())
            .and_then(|s| s.job_template.spec.as_ref())
            .and_then(|js| js.template.spec.as_ref()),
        _ => None,
    };

    let pod_selector: Option<&BTreeMap<String, String>> = match kind {
        "Deployment" => ctx
            .deployments
            .iter()
            .find(|d| d.metadata.name.as_deref() == Some(name))
            .and_then(|d| d.spec.as_ref())
            .and_then(|s| s.selector.match_labels.as_ref()),
        "ReplicaSet" => ctx
            .replicasets
            .iter()
            .find(|r| r.metadata.name.as_deref() == Some(name))
            .and_then(|r| r.spec.as_ref())
            .and_then(|s| s.selector.match_labels.as_ref()),
        "StatefulSet" => ctx
            .statefulsets
            .iter()
            .find(|s| s.metadata.name.as_deref() == Some(name))
            .and_then(|s| s.spec.as_ref())
            .and_then(|s| s.selector.match_labels.as_ref()),
        "DaemonSet" => ctx
            .daemonsets
            .iter()
            .find(|d| d.metadata.name.as_deref() == Some(name))
            .and_then(|d| d.spec.as_ref())
            .and_then(|s| s.selector.match_labels.as_ref()),
        _ => None,
    };

    if let Some(sel) = pod_selector {
        let mut svc_names = BTreeSet::new();
        let mut matched_svcs = Vec::new();
        for svc in ctx.services {
            let Some(svc_sel) = svc.spec.as_ref().and_then(|s| s.selector.as_ref()) else {
                continue;
            };
            if selector_matches_labels(svc_sel, sel)
                && let Some(svc_name) = svc.metadata.name.as_deref().filter(|n| !n.is_empty())
            {
                svc_names.insert(svc_name.to_string());
                matched_svcs.push(RelatedResourceRef {
                    kind: "Service".to_string(),
                    name: svc_name.to_string(),
                    namespace: ns_opt.clone(),
                    group: RelationshipGroup::Upstream,
                    role_hint: None,
                    status: svc.spec.as_ref().and_then(|s| s.type_.clone()),
                });
            }
        }
        matched_svcs.sort_by(|a, b| a.name.cmp(&b.name));
        let mut upstream = collect_upstream_ingresses_for_services(&svc_names, namespace, ctx.ingresses);
        upstream.extend(matched_svcs);
        upstream.extend(rels);
        rels = upstream;
    }

    match kind {
        "Deployment" => {
            for rs in ctx.replicasets {
                let owned = rs
                    .metadata
                    .owner_references
                    .as_ref()
                    .is_some_and(|owners| {
                        owners
                            .iter()
                            .any(|o| o.kind == "Deployment" && o.name == name)
                    });
                if owned
                    && let Some(rs_name) = rs.metadata.name.as_deref().filter(|n| !n.is_empty())
                {
                    let ready = rs.status.as_ref().and_then(|s| s.ready_replicas).unwrap_or(0);
                    let desired = rs.spec.as_ref().and_then(|s| s.replicas).unwrap_or(0);
                    rels.push(RelatedResourceRef {
                        kind: "ReplicaSet".to_string(),
                        name: rs_name.to_string(),
                        namespace: ns_opt.clone(),
                        group: RelationshipGroup::Targets,
                        role_hint: None,
                        status: Some(format!("{ready}/{desired}")),
                    });
                }
            }
            if let Some(sel) = pod_selector {
                let pods: Vec<&Pod> = ctx
                    .pods
                    .iter()
                    .filter(|p| {
                        p.metadata
                            .labels
                            .as_ref()
                            .is_some_and(|l| selector_matches_labels(sel, l))
                    })
                    .collect();
                let (pod_refs, t) = collect_sorted_capped_pods(pods, namespace, None);
                rels.extend(pod_refs);
                truncated = t;
            }
        }
        "CronJob" => {
            for job in ctx.jobs {
                let owned = job
                    .metadata
                    .owner_references
                    .as_ref()
                    .is_some_and(|owners| {
                        owners
                            .iter()
                            .any(|o| o.kind == "CronJob" && o.name == name)
                    });
                if owned
                    && let Some(job_name) = job.metadata.name.as_deref().filter(|n| !n.is_empty())
                {
                    rels.push(RelatedResourceRef {
                        kind: "Job".to_string(),
                        name: job_name.to_string(),
                        namespace: ns_opt.clone(),
                        group: RelationshipGroup::Targets,
                        role_hint: None,
                        status: None,
                    });
                }
            }
        }
        "ReplicaSet" | "StatefulSet" | "DaemonSet" | "Job" => {
            let owned_pods: Vec<&Pod> = ctx
                .pods
                .iter()
                .filter(|p| {
                    let direct_owner = p
                        .metadata
                        .owner_references
                        .as_ref()
                        .is_some_and(|owners| {
                            owners.iter().any(|o| o.kind == kind && o.name == name)
                        });
                    direct_owner
                        || pod_selector.is_some_and(|sel| {
                            p.metadata
                                .labels
                                .as_ref()
                                .is_some_and(|l| selector_matches_labels(sel, l))
                        })
                })
                .collect();
            let (pod_refs, t) = collect_sorted_capped_pods(owned_pods, namespace, None);
            rels.extend(pod_refs);
            truncated = t;
        }
        _ => {}
    }

    if let Some(spec) = template_spec {
        rels.extend(extract_pod_template_config_storage_refs(spec, namespace));
    }

    (rels, truncated)
}

pub fn resolve_relationships_for_config_or_storage(
    kind: &str,
    namespace: &str,
    name: &str,
    ctx: &NamespaceGraphContext<'_>,
) -> (Vec<RelatedResourceRef>, usize) {
    let matching_pods: Vec<&Pod> = ctx
        .pods
        .iter()
        .filter(|pod| {
            extract_pod_config_storage_refs(pod)
                .iter()
                .any(|r| r.kind == kind && r.name == name)
        })
        .collect();
    collect_sorted_capped_pods(matching_pods, namespace, Some("consumer"))
}

pub fn resolve_relationships(
    kind: &str,
    namespace: &str,
    name: &str,
    ctx: &NamespaceGraphContext<'_>,
) -> (Vec<RelatedResourceRef>, usize) {
    match kind {
        "Pod" => match ctx
            .pods
            .iter()
            .find(|p| p.metadata.name.as_deref() == Some(name))
        {
            Some(pod) => resolve_relationships_for_pod(pod, ctx),
            None => (Vec::new(), 0),
        },
        "Service" => match ctx
            .services
            .iter()
            .find(|s| s.metadata.name.as_deref() == Some(name))
        {
            Some(svc) => resolve_relationships_for_service(svc, ctx),
            None => (Vec::new(), 0),
        },
        "Ingress" => match ctx
            .ingresses
            .iter()
            .find(|i| i.metadata.name.as_deref() == Some(name))
        {
            Some(ing) => (resolve_relationships_for_ingress(ing, ctx), 0),
            None => (Vec::new(), 0),
        },
        "ConfigMap" | "Secret" | "PersistentVolumeClaim" => {
            resolve_relationships_for_config_or_storage(kind, namespace, name, ctx)
        }
        "Deployment" | "ReplicaSet" | "StatefulSet" | "DaemonSet" | "Job" | "CronJob" => {
            resolve_relationships_for_workload(kind, namespace, name, ctx)
        }
        _ => (Vec::new(), 0),
    }
}

fn unwrap_optional_list<T: Clone>(
    label: &str,
    result: Result<kube::core::ObjectList<T>, kube::Error>,
    warnings: &mut Vec<String>,
) -> Vec<T> {
    match result {
        Ok(list) => list.items,
        Err(kube::Error::Api(resp)) if resp.code == 403 || resp.code == 401 => {
            warnings.push(format!("{label} (RBAC {})", resp.code));
            Vec::new()
        }
        Err(kube::Error::Api(resp)) if resp.code == 404 => Vec::new(),
        Err(err) => {
            warnings.push(format!("{label} ({err})"));
            Vec::new()
        }
    }
}

pub async fn fetch_resource_context(
    client: &Client,
    kind: &str,
    namespace: &str,
    name: &str,
) -> Result<ResourceContextSnapshot, String> {
    let lp = ListParams::default();
    let ns_owned = namespace.to_string();
    let name_owned = name.to_string();
    let kind_owned = kind.to_string();
    let client_cloned = client.clone();

    let fetched = tokio::time::timeout(DIAGNOSTICS_FETCH_TIMEOUT, async move {
        let pods_api: Api<Pod> = Api::namespaced(client_cloned.clone(), &ns_owned);
        let rs_api: Api<ReplicaSet> = Api::namespaced(client_cloned.clone(), &ns_owned);
        let dep_api: Api<Deployment> = Api::namespaced(client_cloned.clone(), &ns_owned);
        let sts_api: Api<StatefulSet> = Api::namespaced(client_cloned.clone(), &ns_owned);
        let ds_api: Api<DaemonSet> = Api::namespaced(client_cloned.clone(), &ns_owned);
        let job_api: Api<Job> = Api::namespaced(client_cloned.clone(), &ns_owned);
        let cj_api: Api<CronJob> = Api::namespaced(client_cloned.clone(), &ns_owned);
        let svc_api: Api<Service> = Api::namespaced(client_cloned.clone(), &ns_owned);
        let ing_api: Api<Ingress> = Api::namespaced(client_cloned.clone(), &ns_owned);

        let events_fut = async {
            if kind_owned == "Pod" {
                fetch_resource_events(&client_cloned, Some(&ns_owned), Some(&name_owned)).await
            } else {
                Ok(Vec::new())
            }
        };

        tokio::join!(
            pods_api.list(&lp),
            rs_api.list(&lp),
            dep_api.list(&lp),
            sts_api.list(&lp),
            ds_api.list(&lp),
            job_api.list(&lp),
            cj_api.list(&lp),
            svc_api.list(&lp),
            ing_api.list(&lp),
            events_fut,
        )
    })
    .await
    .map_err(|_| format!("Timed out loading context for {kind}/{name}"))?;

    let (
        pods_res,
        rs_res,
        dep_res,
        sts_res,
        ds_res,
        job_res,
        cj_res,
        svc_res,
        ing_res,
        events_res,
    ) = fetched;

    let mut partial_warnings = Vec::new();
    let pods = unwrap_optional_list("Pods", pods_res, &mut partial_warnings);
    let replicasets = unwrap_optional_list("ReplicaSets", rs_res, &mut partial_warnings);
    let deployments = unwrap_optional_list("Deployments", dep_res, &mut partial_warnings);
    let statefulsets = unwrap_optional_list("StatefulSets", sts_res, &mut partial_warnings);
    let daemonsets = unwrap_optional_list("DaemonSets", ds_res, &mut partial_warnings);
    let jobs = unwrap_optional_list("Jobs", job_res, &mut partial_warnings);
    let cronjobs = unwrap_optional_list("CronJobs", cj_res, &mut partial_warnings);
    let services = unwrap_optional_list("Services", svc_res, &mut partial_warnings);
    let ingresses = unwrap_optional_list("Ingresses", ing_res, &mut partial_warnings);
    let events = match events_res {
        Ok(ev) => ev,
        Err(msg) => {
            if kind == "Pod" {
                partial_warnings.push(format!("Events ({msg})"));
            }
            Vec::new()
        }
    };

    let ctx = NamespaceGraphContext {
        pods: &pods,
        replicasets: &replicasets,
        deployments: &deployments,
        statefulsets: &statefulsets,
        daemonsets: &daemonsets,
        jobs: &jobs,
        cronjobs: &cronjobs,
        services: &services,
        ingresses: &ingresses,
    };

    let diagnostics = if kind == "Pod" {
        pods.iter()
            .find(|p| p.metadata.name.as_deref() == Some(name))
            .map(|pod| extract_pod_diagnostics(pod, &events))
    } else {
        None
    };

    let (relationships, truncated_pod_count) = resolve_relationships(kind, namespace, name, &ctx);

    Ok(ResourceContextSnapshot {
        kind: kind.to_string(),
        namespace: namespace.to_string(),
        name: name.to_string(),
        diagnostics,
        relationships,
        truncated_pod_count,
        partial_warnings,
    })
}

#[cfg(test)]
#[path = "tests/diagnostics.rs"]
mod tests;
