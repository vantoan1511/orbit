use super::*;
use k8s_openapi::api::apps::v1::{
    ControllerRevision, Deployment, DeploymentSpec, ReplicaSet, ReplicaSetSpec, ReplicaSetStatus,
};
use k8s_openapi::api::core::v1::{Container, PodSpec, PodTemplateSpec};
use k8s_openapi::apimachinery::pkg::apis::meta::v1::{ObjectMeta, OwnerReference};
use k8s_openapi::apimachinery::pkg::runtime::RawExtension;
use std::collections::BTreeMap;

fn make_pod_template(image: &str, hash: Option<&str>) -> PodTemplateSpec {
    let mut labels = BTreeMap::new();
    labels.insert("app".to_string(), "api".to_string());
    if let Some(h) = hash {
        labels.insert("pod-template-hash".to_string(), h.to_string());
    }
    PodTemplateSpec {
        metadata: Some(ObjectMeta {
            labels: Some(labels),
            ..Default::default()
        }),
        spec: Some(PodSpec {
            containers: vec![Container {
                name: "api".to_string(),
                image: Some(image.to_string()),
                ..Default::default()
            }],
            ..Default::default()
        }),
    }
}

fn make_owner_ref(uid: &str, kind: &str, name: &str) -> OwnerReference {
    OwnerReference {
        api_version: "apps/v1".to_string(),
        kind: kind.to_string(),
        name: name.to_string(),
        uid: uid.to_string(),
        controller: Some(true),
        ..Default::default()
    }
}

#[test]
fn test_build_pause_patch_true_and_false() {
    assert_eq!(
        build_pause_patch(true),
        serde_json::json!({ "spec": { "paused": true } })
    );
    assert_eq!(
        build_pause_patch(false),
        serde_json::json!({ "spec": { "paused": false } })
    );
}

#[test]
fn test_strip_pod_template_hash_removes_only_hash_label() {
    let mut template = serde_json::json!({
        "metadata": {
            "labels": {
                "app": "api",
                "pod-template-hash": "7d9f8c6b4"
            }
        },
        "spec": {}
    });

    strip_pod_template_hash(&mut template);

    let labels = template["metadata"]["labels"].as_object().unwrap();
    assert_eq!(labels.get("app").and_then(|v| v.as_str()), Some("api"));
    assert!(!labels.contains_key("pod-template-hash"));

    let mut only_hash = serde_json::json!({
        "metadata": {
            "labels": {
                "pod-template-hash": "abc123"
            }
        }
    });
    strip_pod_template_hash(&mut only_hash);
    assert!(only_hash["metadata"].get("labels").is_none());
}

#[test]
fn test_build_deployment_rollback_patch_strips_hash_and_sets_change_cause() {
    let target = serde_json::json!({
        "metadata": {
            "labels": {
                "app": "api",
                "pod-template-hash": "5b2c1a9f1"
            }
        },
        "spec": {
            "containers": [{ "name": "api", "image": "ghcr.io/acme/api:v1.4.1" }]
        }
    });

    let patch = build_deployment_rollback_patch(&target, Some("Rollback to v1.4.1"));
    assert!(patch["spec"]["template"]["metadata"]["labels"]
        .get("pod-template-hash")
        .is_none());
    assert_eq!(
        patch["spec"]["template"]["metadata"]["labels"]["app"],
        "api"
    );
    assert_eq!(
        patch["metadata"]["annotations"]["kubernetes.io/change-cause"],
        "Rollback to v1.4.1"
    );

    let cleared = build_deployment_rollback_patch(&target, None);
    assert!(cleared["metadata"]["annotations"]["kubernetes.io/change-cause"].is_null());
}

#[test]
fn test_extract_deployment_revisions_filters_by_owner_uid_and_sorts_desc() {
    let deployment = Deployment {
        metadata: ObjectMeta {
            name: Some("api".to_string()),
            namespace: Some("prod".to_string()),
            uid: Some("dep-uid-1".to_string()),
            annotations: Some(BTreeMap::from([(
                REVISION_ANNOTATION.to_string(),
                "3".to_string(),
            )])),
            ..Default::default()
        },
        spec: Some(DeploymentSpec {
            paused: Some(true),
            template: make_pod_template("ghcr.io/acme/api:v1.4.2", None),
            ..Default::default()
        }),
        status: None,
    };

    let rs_old = ReplicaSet {
        metadata: ObjectMeta {
            name: Some("api-rev1".to_string()),
            owner_references: Some(vec![make_owner_ref("dep-uid-1", "Deployment", "api")]),
            annotations: Some(BTreeMap::from([
                (REVISION_ANNOTATION.to_string(), "1".to_string()),
                (
                    CHANGE_CAUSE_ANNOTATION.to_string(),
                    "Initial release".to_string(),
                ),
            ])),
            ..Default::default()
        },
        spec: Some(ReplicaSetSpec {
            template: Some(make_pod_template("ghcr.io/acme/api:v1.4.0", Some("hash1"))),
            ..Default::default()
        }),
        status: Some(ReplicaSetStatus {
            replicas: 0,
            ..Default::default()
        }),
    };

    let rs_current = ReplicaSet {
        metadata: ObjectMeta {
            name: Some("api-rev3".to_string()),
            owner_references: Some(vec![make_owner_ref("dep-uid-1", "Deployment", "api")]),
            annotations: Some(BTreeMap::from([
                (REVISION_ANNOTATION.to_string(), "3".to_string()),
                (
                    CHANGE_CAUSE_ANNOTATION.to_string(),
                    "Bump to v1.4.2".to_string(),
                ),
            ])),
            ..Default::default()
        },
        spec: Some(ReplicaSetSpec {
            template: Some(make_pod_template("ghcr.io/acme/api:v1.4.2", Some("hash3"))),
            ..Default::default()
        }),
        status: Some(ReplicaSetStatus {
            replicas: 2,
            ..Default::default()
        }),
    };

    let rs_other = ReplicaSet {
        metadata: ObjectMeta {
            name: Some("other-rev9".to_string()),
            owner_references: Some(vec![make_owner_ref("other-uid", "Deployment", "other")]),
            annotations: Some(BTreeMap::from([(
                REVISION_ANNOTATION.to_string(),
                "9".to_string(),
            )])),
            ..Default::default()
        },
        spec: Some(ReplicaSetSpec {
            template: Some(make_pod_template("other:latest", Some("hash9"))),
            ..Default::default()
        }),
        status: None,
    };

    let snapshot = extract_deployment_revisions(&deployment, &[rs_old, rs_other, rs_current]);
    assert_eq!(snapshot.kind, "Deployment");
    assert_eq!(snapshot.namespace, "prod");
    assert_eq!(snapshot.name, "api");
    assert_eq!(snapshot.current_revision, Some(3));
    assert!(snapshot.paused);
    assert!(snapshot.supports_pause);
    assert_eq!(snapshot.revisions.len(), 2);
    assert_eq!(snapshot.revisions[0].revision, 3);
    assert!(snapshot.revisions[0].is_current);
    assert_eq!(snapshot.revisions[0].source_name, "api-rev3");
    assert_eq!(snapshot.revisions[0].replicas, Some(2));
    assert_eq!(snapshot.revisions[1].revision, 1);
    assert!(!snapshot.revisions[1].is_current);
    assert_eq!(
        snapshot.revisions[1].change_cause.as_deref(),
        Some("Initial release")
    );
    assert_eq!(snapshot.revisions[1].images, vec!["ghcr.io/acme/api:v1.4.0"]);
    assert!(snapshot.revisions[1].rollback_patch["metadata"]["labels"]
        .get("pod-template-hash")
        .is_none());
}

#[test]
fn test_extract_controller_revisions_for_statefulset_and_daemonset() {
    let rev1 = ControllerRevision {
        metadata: ObjectMeta {
            name: Some("db-rev1".to_string()),
            owner_references: Some(vec![make_owner_ref("sts-uid-1", "StatefulSet", "db")]),
            ..Default::default()
        },
        revision: 1,
        data: Some(RawExtension(serde_json::json!({
            "spec": {
                "template": {
                    "spec": {
                        "containers": [{ "name": "postgres", "image": "postgres:16.2" }]
                    }
                }
            }
        }))),
    };
    let rev2 = ControllerRevision {
        metadata: ObjectMeta {
            name: Some("db-rev2".to_string()),
            owner_references: Some(vec![make_owner_ref("sts-uid-1", "StatefulSet", "db")]),
            ..Default::default()
        },
        revision: 2,
        data: Some(RawExtension(serde_json::json!({
            "spec": {
                "template": {
                    "spec": {
                        "containers": [{ "name": "postgres", "image": "postgres:16.4" }]
                    }
                }
            }
        }))),
    };
    let foreign = ControllerRevision {
        metadata: ObjectMeta {
            name: Some("other-rev5".to_string()),
            owner_references: Some(vec![make_owner_ref("other-uid", "StatefulSet", "other")]),
            ..Default::default()
        },
        revision: 5,
        data: None,
    };

    let sts_snapshot = extract_controller_revisions(
        "StatefulSet",
        Some("sts-uid-1"),
        "db",
        "data",
        Some("db-rev2"),
        "spec: {}\n".to_string(),
        &[rev1, foreign, rev2],
    );
    assert!(!sts_snapshot.supports_pause);
    assert!(!sts_snapshot.paused);
    assert_eq!(sts_snapshot.current_revision, Some(2));
    assert_eq!(sts_snapshot.revisions.len(), 2);
    assert_eq!(sts_snapshot.revisions[0].revision, 2);
    assert!(sts_snapshot.revisions[0].is_current);
    assert_eq!(sts_snapshot.revisions[0].images, vec!["postgres:16.4"]);
    assert_eq!(sts_snapshot.revisions[1].revision, 1);
    assert!(!sts_snapshot.revisions[1].is_current);
    assert_eq!(
        sts_snapshot.revisions[1].source_kind,
        RolloutRevisionSourceKind::ControllerRevision
    );

    let ds_snapshot = extract_controller_revisions(
        "DaemonSet",
        Some("ds-uid-1"),
        "agent",
        "kube-system",
        None,
        String::new(),
        &[],
    );
    assert_eq!(ds_snapshot.kind, "DaemonSet");
    assert!(!ds_snapshot.supports_pause);
    assert!(ds_snapshot.revisions.is_empty());
}

#[test]
fn test_compute_rollback_diff_highlights_image_change() {
    let current = "containers:\n- name: api\n  image: ghcr.io/acme/api:v1.4.2\n";
    let target = "containers:\n- name: api\n  image: ghcr.io/acme/api:v1.4.1\n";

    let diff = compute_rollback_diff(current, target);
    assert!(!diff.is_create);
    assert_eq!(diff.removed_count, 1);
    assert_eq!(diff.added_count, 1);
}
