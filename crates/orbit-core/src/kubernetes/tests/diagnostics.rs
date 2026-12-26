use chrono::{Duration, Utc};
use k8s_openapi::api::core::v1::{
    ConfigMapEnvSource, ConfigMapKeySelector, ConfigMapProjection, ConfigMapVolumeSource,
    Container, ContainerState, ContainerStateRunning, ContainerStateTerminated,
    ContainerStateWaiting, ContainerStatus, EnvFromSource, EnvVar, EnvVarSource,
    LocalObjectReference, PersistentVolumeClaimVolumeSource, Pod, PodCondition, PodSpec,
    PodStatus, ProjectedVolumeSource, SecretEnvSource, SecretKeySelector, SecretProjection,
    SecretVolumeSource, Volume, VolumeProjection,
};
use k8s_openapi::apimachinery::pkg::apis::meta::v1::{ObjectMeta, Time};

use super::*;
use crate::kubernetes::models::EventInfo;

fn make_event(r#type: &str, reason: &str, message: &str, count: i32, age: &str) -> EventInfo {
    EventInfo {
        uid: format!("{reason}-{count}"),
        name: format!("ev-{reason}-{count}"),
        time: age.to_string(),
        r#type: r#type.to_string(),
        reason: reason.to_string(),
        object_name: "api-server-7d9f".to_string(),
        object_kind: "Pod".to_string(),
        message: message.to_string(),
        namespace: "prod".to_string(),
        source: "kubelet".to_string(),
        first_seen: String::new(),
        last_seen: String::new(),
        count,
        labels: Default::default(),
        annotations: Default::default(),
    }
}

fn healthy_pod() -> Pod {
    Pod {
        metadata: ObjectMeta {
            name: Some("api-server-7d9f".to_string()),
            namespace: Some("prod".to_string()),
            ..Default::default()
        },
        status: Some(PodStatus {
            phase: Some("Running".to_string()),
            conditions: Some(vec![PodCondition {
                type_: "Ready".to_string(),
                status: "True".to_string(),
                ..Default::default()
            }]),
            container_statuses: Some(vec![ContainerStatus {
                name: "api".to_string(),
                ready: true,
                started: Some(true),
                restart_count: 0,
                state: Some(ContainerState {
                    running: Some(ContainerStateRunning::default()),
                    ..Default::default()
                }),
                ..Default::default()
            }]),
            ..Default::default()
        }),
        ..Default::default()
    }
}

#[test]
fn test_extract_pod_diagnostics_healthy_pod_is_not_flagged() {
    let pod = healthy_pod();
    let events = vec![make_event("Normal", "Started", "Started container api", 1, "5m")];

    let diag = extract_pod_diagnostics(&pod, &events);
    assert!(!diag.is_unhealthy_or_restarted);
    assert_eq!(diag.severity, DiagnosticSeverity::Info);
    assert!(diag.failing_probes.is_empty());
    assert!(diag.condition_issues.is_empty());
    assert_eq!(diag.total_warning_count, 0);
    assert!(diag.primary_previous_logs_container.is_none());
}

#[test]
fn test_extract_pod_diagnostics_oomkilled_and_crashloopbackoff() {
    let finished_at = Time(Utc::now() - Duration::minutes(2));
    let pod = Pod {
        metadata: ObjectMeta {
            name: Some("api-server-7d9f".to_string()),
            namespace: Some("prod".to_string()),
            ..Default::default()
        },
        status: Some(PodStatus {
            phase: Some("Running".to_string()),
            container_statuses: Some(vec![ContainerStatus {
                name: "api".to_string(),
                ready: false,
                started: Some(false),
                restart_count: 5,
                state: Some(ContainerState {
                    waiting: Some(ContainerStateWaiting {
                        reason: Some("CrashLoopBackOff".to_string()),
                        message: Some("back-off 2m40s restarting failed container".to_string()),
                    }),
                    ..Default::default()
                }),
                last_state: Some(ContainerState {
                    terminated: Some(ContainerStateTerminated {
                        reason: Some("OOMKilled".to_string()),
                        exit_code: 137,
                        signal: Some(9),
                        message: Some("out of memory".to_string()),
                        finished_at: Some(finished_at),
                        ..Default::default()
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            }]),
            ..Default::default()
        }),
        ..Default::default()
    };

    let diag = extract_pod_diagnostics(&pod, &[]);
    assert!(diag.is_unhealthy_or_restarted);
    assert_eq!(diag.severity, DiagnosticSeverity::Critical);
    assert_eq!(diag.primary_previous_logs_container.as_deref(), Some("api"));
    assert_eq!(diag.containers.len(), 1);
    let c = &diag.containers[0];
    assert_eq!(c.waiting_reason.as_deref(), Some("CrashLoopBackOff"));
    assert_eq!(c.last_termination_reason.as_deref(), Some("OOMKilled"));
    assert_eq!(c.last_exit_code, Some(137));
    assert_eq!(c.last_signal, Some(9));
    assert!(c.has_previous_logs);
    assert!(c.last_finished_age.is_some());
    assert!(diag.headline.contains("OOMKilled"));
    assert!(diag.headline.contains("137"));
}

#[test]
fn test_extract_pod_diagnostics_parses_failing_probes_and_warning_events() {
    let pod = healthy_pod();
    let events = vec![
        make_event("Warning", "Unhealthy", "Liveness probe failed: HTTP 500", 4, "1m"),
        make_event("Warning", "Unhealthy", "Readiness probe failed: timeout", 3, "2m"),
        make_event("Warning", "Unhealthy", "Startup probe failed: refused", 2, "3m"),
        make_event("Warning", "BackOff", "Back-off restarting failed container", 5, "30s"),
        make_event("Warning", "FailedScheduling", "0/3 nodes available", 1, "4m"),
        make_event("Warning", "Evicted", "Disk pressure", 1, "5m"),
        make_event("Normal", "Pulled", "Pulled image", 1, "6m"),
    ];

    let diag = extract_pod_diagnostics(&pod, &events);
    assert!(diag.is_unhealthy_or_restarted);
    assert_eq!(diag.severity, DiagnosticSeverity::Warning);
    assert_eq!(diag.total_warning_count, 6);
    assert_eq!(diag.recent_warnings.len(), MAX_RECENT_WARNING_EVENTS);
    assert_eq!(diag.failing_probes.len(), 3);
    assert_eq!(diag.failing_probes[0].probe_type, "Liveness");
    assert_eq!(diag.failing_probes[0].count, 4);
    assert_eq!(diag.failing_probes[1].probe_type, "Readiness");
    assert_eq!(diag.failing_probes[2].probe_type, "Startup");
}

#[test]
fn test_extract_pod_diagnostics_captures_init_container_and_condition_failures() {
    let pod = Pod {
        metadata: ObjectMeta {
            name: Some("worker-1".to_string()),
            namespace: Some("prod".to_string()),
            ..Default::default()
        },
        status: Some(PodStatus {
            phase: Some("Pending".to_string()),
            conditions: Some(vec![PodCondition {
                type_: "PodScheduled".to_string(),
                status: "False".to_string(),
                reason: Some("Unschedulable".to_string()),
                message: Some("0/3 nodes available: insufficient memory".to_string()),
                ..Default::default()
            }]),
            init_container_statuses: Some(vec![ContainerStatus {
                name: "migrate".to_string(),
                ready: false,
                restart_count: 1,
                state: Some(ContainerState {
                    waiting: Some(ContainerStateWaiting {
                        reason: Some("ImagePullBackOff".to_string()),
                        message: Some("Back-off pulling image".to_string()),
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            }]),
            ..Default::default()
        }),
        ..Default::default()
    };

    let diag = extract_pod_diagnostics(&pod, &[]);
    assert!(diag.is_unhealthy_or_restarted);
    assert_eq!(diag.severity, DiagnosticSeverity::Critical);
    assert_eq!(diag.containers.len(), 1);
    assert!(diag.containers[0].is_init);
    assert_eq!(diag.containers[0].name, "migrate");
    assert_eq!(diag.condition_issues.len(), 1);
    assert_eq!(diag.condition_issues[0].condition_type, "PodScheduled");
    assert_eq!(diag.condition_issues[0].reason.as_deref(), Some("Unschedulable"));
}

#[test]
fn test_extract_pod_config_storage_refs_deduplicates_all_sources() {
    let pod = Pod {
        metadata: ObjectMeta {
            name: Some("api-1".to_string()),
            namespace: Some("prod".to_string()),
            ..Default::default()
        },
        spec: Some(PodSpec {
            volumes: Some(vec![
                Volume {
                    name: "cfg-vol".to_string(),
                    config_map: Some(ConfigMapVolumeSource {
                        name: "app-cfg".to_string(),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                Volume {
                    name: "sec-vol".to_string(),
                    secret: Some(SecretVolumeSource {
                        secret_name: Some("db-creds".to_string()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                Volume {
                    name: "proj".to_string(),
                    projected: Some(ProjectedVolumeSource {
                        sources: Some(vec![
                            VolumeProjection {
                                config_map: Some(ConfigMapProjection {
                                    name: "app-cfg".to_string(),
                                    ..Default::default()
                                }),
                                ..Default::default()
                            },
                            VolumeProjection {
                                secret: Some(SecretProjection {
                                    name: "proj-sec".to_string(),
                                    ..Default::default()
                                }),
                                ..Default::default()
                            },
                        ]),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                Volume {
                    name: "data".to_string(),
                    persistent_volume_claim: Some(PersistentVolumeClaimVolumeSource {
                        claim_name: "pg-data".to_string(),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            ]),
            image_pull_secrets: Some(vec![LocalObjectReference {
                name: "reg-cred".to_string(),
            }]),
            containers: vec![Container {
                name: "api".to_string(),
                env: Some(vec![
                    EnvVar {
                        name: "FOO".to_string(),
                        value_from: Some(EnvVarSource {
                            config_map_key_ref: Some(ConfigMapKeySelector {
                                name: "app-cfg".to_string(),
                                key: "foo".to_string(),
                                ..Default::default()
                            }),
                            ..Default::default()
                        }),
                        ..Default::default()
                    },
                    EnvVar {
                        name: "PASS".to_string(),
                        value_from: Some(EnvVarSource {
                            secret_key_ref: Some(SecretKeySelector {
                                name: "db-creds".to_string(),
                                key: "pass".to_string(),
                                ..Default::default()
                            }),
                            ..Default::default()
                        }),
                        ..Default::default()
                    },
                ]),
                env_from: Some(vec![
                    EnvFromSource {
                        config_map_ref: Some(ConfigMapEnvSource {
                            name: "extra-cfg".to_string(),
                            ..Default::default()
                        }),
                        ..Default::default()
                    },
                    EnvFromSource {
                        secret_ref: Some(SecretEnvSource {
                            name: "extra-sec".to_string(),
                            ..Default::default()
                        }),
                        ..Default::default()
                    },
                ]),
                ..Default::default()
            }],
            ..Default::default()
        }),
        ..Default::default()
    };

    let refs = extract_pod_config_storage_refs(&pod);
    let keys: Vec<(&str, &str)> = refs
        .iter()
        .map(|r| (r.kind.as_str(), r.name.as_str()))
        .collect();
    assert_eq!(
        keys,
        vec![
            ("ConfigMap", "app-cfg"),
            ("ConfigMap", "extra-cfg"),
            ("PersistentVolumeClaim", "pg-data"),
            ("Secret", "db-creds"),
            ("Secret", "extra-sec"),
            ("Secret", "proj-sec"),
            ("Secret", "reg-cred"),
        ]
    );
    assert!(refs.iter().all(|r| r.group == RelationshipGroup::ConfigAndStorage));
    assert!(refs.iter().all(|r| r.namespace.as_deref() == Some("prod")));
}

fn app_labels(val: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    map.insert("app".to_string(), val.to_string());
    map
}

fn owner(kind: &str, name: &str) -> k8s_openapi::apimachinery::pkg::apis::meta::v1::OwnerReference {
    k8s_openapi::apimachinery::pkg::apis::meta::v1::OwnerReference {
        api_version: "apps/v1".to_string(),
        kind: kind.to_string(),
        name: name.to_string(),
        uid: format!("uid-{kind}-{name}"),
        controller: Some(true),
        ..Default::default()
    }
}

#[test]
fn test_resolve_relationships_for_pod_full_chain() {
    use k8s_openapi::api::apps::v1::{Deployment, ReplicaSet};
    use k8s_openapi::api::core::v1::{Service, ServiceSpec};
    use k8s_openapi::api::networking::v1::{
        HTTPIngressPath, HTTPIngressRuleValue, Ingress, IngressBackend, IngressRule,
        IngressServiceBackend, IngressSpec,
    };

    let pod = Pod {
        metadata: ObjectMeta {
            name: Some("api-7d9f-abc".to_string()),
            namespace: Some("prod".to_string()),
            labels: Some(app_labels("api")),
            owner_references: Some(vec![owner("ReplicaSet", "api-7d9f")]),
            ..Default::default()
        },
        spec: Some(PodSpec {
            volumes: Some(vec![Volume {
                name: "cfg".to_string(),
                config_map: Some(ConfigMapVolumeSource {
                    name: "app-cfg".to_string(),
                    ..Default::default()
                }),
                ..Default::default()
            }]),
            ..Default::default()
        }),
        ..Default::default()
    };
    let rs = ReplicaSet {
        metadata: ObjectMeta {
            name: Some("api-7d9f".to_string()),
            namespace: Some("prod".to_string()),
            owner_references: Some(vec![owner("Deployment", "api")]),
            ..Default::default()
        },
        ..Default::default()
    };
    let dep = Deployment {
        metadata: ObjectMeta {
            name: Some("api".to_string()),
            namespace: Some("prod".to_string()),
            ..Default::default()
        },
        ..Default::default()
    };
    let svc = Service {
        metadata: ObjectMeta {
            name: Some("api-svc".to_string()),
            namespace: Some("prod".to_string()),
            ..Default::default()
        },
        spec: Some(ServiceSpec {
            selector: Some(app_labels("api")),
            type_: Some("ClusterIP".to_string()),
            ..Default::default()
        }),
        ..Default::default()
    };
    let ing = Ingress {
        metadata: ObjectMeta {
            name: Some("api-gw".to_string()),
            namespace: Some("prod".to_string()),
            ..Default::default()
        },
        spec: Some(IngressSpec {
            rules: Some(vec![IngressRule {
                http: Some(HTTPIngressRuleValue {
                    paths: vec![HTTPIngressPath {
                        backend: IngressBackend {
                            service: Some(IngressServiceBackend {
                                name: "api-svc".to_string(),
                                ..Default::default()
                            }),
                            ..Default::default()
                        },
                        path_type: "Prefix".to_string(),
                        ..Default::default()
                    }],
                }),
                ..Default::default()
            }]),
            ..Default::default()
        }),
        ..Default::default()
    };

    let ctx = NamespaceGraphContext {
        pods: std::slice::from_ref(&pod),
        replicasets: std::slice::from_ref(&rs),
        deployments: std::slice::from_ref(&dep),
        services: std::slice::from_ref(&svc),
        ingresses: std::slice::from_ref(&ing),
        ..Default::default()
    };

    let (rels, truncated) = resolve_relationships_for_pod(&pod, &ctx);
    assert_eq!(truncated, 0);
    let summary: Vec<(RelationshipGroup, &str, &str)> = rels
        .iter()
        .map(|r| (r.group, r.kind.as_str(), r.name.as_str()))
        .collect();
    assert_eq!(
        summary,
        vec![
            (RelationshipGroup::Upstream, "Ingress", "api-gw"),
            (RelationshipGroup::Upstream, "Service", "api-svc"),
            (RelationshipGroup::Ownership, "Deployment", "api"),
            (RelationshipGroup::Ownership, "ReplicaSet", "api-7d9f"),
            (RelationshipGroup::ConfigAndStorage, "ConfigMap", "app-cfg"),
        ]
    );
}

#[test]
fn test_resolve_relationships_for_service_and_ingress_bidirectional() {
    use k8s_openapi::api::core::v1::{Service, ServiceSpec};
    use k8s_openapi::api::networking::v1::{
        HTTPIngressPath, HTTPIngressRuleValue, Ingress, IngressBackend, IngressRule,
        IngressServiceBackend, IngressSpec, IngressTLS,
    };

    let pod = Pod {
        metadata: ObjectMeta {
            name: Some("api-1".to_string()),
            namespace: Some("prod".to_string()),
            labels: Some(app_labels("api")),
            ..Default::default()
        },
        status: Some(PodStatus {
            phase: Some("Running".to_string()),
            ..Default::default()
        }),
        ..Default::default()
    };
    let svc = Service {
        metadata: ObjectMeta {
            name: Some("api-svc".to_string()),
            namespace: Some("prod".to_string()),
            ..Default::default()
        },
        spec: Some(ServiceSpec {
            selector: Some(app_labels("api")),
            type_: Some("ClusterIP".to_string()),
            ..Default::default()
        }),
        ..Default::default()
    };
    let ing = Ingress {
        metadata: ObjectMeta {
            name: Some("api-gw".to_string()),
            namespace: Some("prod".to_string()),
            ..Default::default()
        },
        spec: Some(IngressSpec {
            default_backend: Some(IngressBackend {
                service: Some(IngressServiceBackend {
                    name: "fallback-svc".to_string(),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            rules: Some(vec![IngressRule {
                http: Some(HTTPIngressRuleValue {
                    paths: vec![HTTPIngressPath {
                        backend: IngressBackend {
                            service: Some(IngressServiceBackend {
                                name: "api-svc".to_string(),
                                ..Default::default()
                            }),
                            ..Default::default()
                        },
                        path_type: "Prefix".to_string(),
                        ..Default::default()
                    }],
                }),
                ..Default::default()
            }]),
            tls: Some(vec![IngressTLS {
                hosts: None,
                secret_name: Some("api-tls".to_string()),
            }]),
            ..Default::default()
        }),
        ..Default::default()
    };
    let ctx = NamespaceGraphContext {
        pods: std::slice::from_ref(&pod),
        services: std::slice::from_ref(&svc),
        ingresses: std::slice::from_ref(&ing),
        ..Default::default()
    };

    let (svc_rels, _) = resolve_relationships_for_service(&svc, &ctx);
    assert!(svc_rels.iter().any(|r| r.group == RelationshipGroup::Upstream && r.kind == "Ingress" && r.name == "api-gw"));
    assert!(svc_rels.iter().any(|r| r.group == RelationshipGroup::Targets && r.kind == "Pod" && r.name == "api-1"));

    let ing_rels = resolve_relationships_for_ingress(&ing, &ctx);
    assert!(ing_rels.iter().any(|r| r.group == RelationshipGroup::Targets && r.kind == "Service" && r.name == "api-svc"));
    assert!(ing_rels.iter().any(|r| r.group == RelationshipGroup::Targets && r.kind == "Service" && r.name == "fallback-svc" && r.role_hint.as_deref() == Some("defaultBackend")));
    assert!(ing_rels.iter().any(|r| r.group == RelationshipGroup::ConfigAndStorage && r.kind == "Secret" && r.name == "api-tls" && r.role_hint.as_deref() == Some("tls")));
}

#[test]
fn test_resolve_relationships_for_configmap_secret_and_pvc() {
    let mut pods = Vec::new();
    for i in 0..15 {
        let unhealthy = i == 14;
        pods.push(Pod {
            metadata: ObjectMeta {
                name: Some(format!("pod-{i:02}")),
                namespace: Some("prod".to_string()),
                ..Default::default()
            },
            spec: Some(PodSpec {
                volumes: Some(vec![Volume {
                    name: "cfg".to_string(),
                    config_map: Some(ConfigMapVolumeSource {
                        name: "shared-cfg".to_string(),
                        ..Default::default()
                    }),
                    ..Default::default()
                }]),
                ..Default::default()
            }),
            status: Some(PodStatus {
                phase: Some(if unhealthy { "Failed" } else { "Running" }.to_string()),
                container_statuses: Some(vec![ContainerStatus {
                    name: "app".to_string(),
                    ready: !unhealthy,
                    restart_count: if unhealthy { 3 } else { 0 },
                    ..Default::default()
                }]),
                ..Default::default()
            }),
        });
    }
    let ctx = NamespaceGraphContext {
        pods: &pods,
        ..Default::default()
    };

    let (rels, truncated) =
        resolve_relationships_for_config_or_storage("ConfigMap", "prod", "shared-cfg", &ctx);
    assert_eq!(rels.len(), MAX_RELATED_POD_CHIPS);
    assert_eq!(truncated, 3);
    // Unhealthy pod-14 is prioritized first.
    assert_eq!(rels[0].name, "pod-14");
}

#[test]
fn test_resolve_relationships_handles_empty_selector_and_missing_owners() {
    use k8s_openapi::api::core::v1::{Service, ServiceSpec};

    let pod = Pod {
        metadata: ObjectMeta {
            name: Some("standalone-pod".to_string()),
            namespace: Some("prod".to_string()),
            labels: Some(app_labels("solo")),
            ..Default::default()
        },
        spec: Some(PodSpec {
            volumes: Some(vec![Volume {
                name: "sec".to_string(),
                secret: Some(SecretVolumeSource {
                    secret_name: Some("solo-sec".to_string()),
                    ..Default::default()
                }),
                ..Default::default()
            }]),
            ..Default::default()
        }),
        ..Default::default()
    };
    let headless_svc = Service {
        metadata: ObjectMeta {
            name: Some("empty-sel-svc".to_string()),
            namespace: Some("prod".to_string()),
            ..Default::default()
        },
        spec: Some(ServiceSpec {
            selector: Some(BTreeMap::new()),
            ..Default::default()
        }),
        ..Default::default()
    };
    let ctx = NamespaceGraphContext {
        pods: std::slice::from_ref(&pod),
        services: std::slice::from_ref(&headless_svc),
        ..Default::default()
    };

    let (svc_rels, _) = resolve_relationships_for_service(&headless_svc, &ctx);
    assert!(svc_rels.is_empty());

    let (pod_rels, _) = resolve_relationships_for_pod(&pod, &ctx);
    assert_eq!(pod_rels.len(), 1);
    assert_eq!(pod_rels[0].kind, "Secret");
    assert_eq!(pod_rels[0].name, "solo-sec");
}
