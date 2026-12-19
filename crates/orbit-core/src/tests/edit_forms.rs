use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STANDARD};
use serde_json::json;

#[test]
fn test_storage_quantity_parsing_and_pvc_expansion_only_validation() {
    assert_eq!(parse_storage_bytes("1Ki"), 1024.0);
    assert_eq!(parse_storage_bytes("2Mi"), 2.0 * 1024.0 * 1024.0);
    assert_eq!(parse_storage_bytes("10Gi"), 10.0 * 1024.0_f64.powi(3));
    assert_eq!(parse_storage_bytes("1Ti"), 1024.0_f64.powi(4));
    assert_eq!(parse_storage_bytes("5k"), 5000.0);
    assert_eq!(parse_storage_bytes("2M"), 2_000_000.0);
    assert_eq!(parse_storage_bytes("3G"), 3_000_000_000.0);

    assert!(is_valid_storage_quantity("10Gi"));
    assert!(is_valid_storage_quantity("512Mi"));
    assert!(!is_valid_storage_quantity(""));
    assert!(!is_valid_storage_quantity("0Gi"));
    assert!(!is_valid_storage_quantity("-5Gi"));
    assert!(!is_valid_storage_quantity("10LightYears"));

    assert!(validate_pvc_storage_expansion("10Gi", "10Gi"));
    assert!(validate_pvc_storage_expansion("10Gi", "20Gi"));
    assert!(!validate_pvc_storage_expansion("10Gi", "5Gi"));
    assert!(!validate_pvc_storage_expansion("10Gi", "invalid"));
}

#[test]
fn test_metadata_fallback_extract_apply_preserves_unmanaged_fields_and_cluster_scope() {
    let cluster_role = json!({
        "apiVersion": "rbac.authorization.k8s.io/v1",
        "kind": "ClusterRole",
        "metadata": {
            "name": "cluster-viewer",
            "resourceVersion": "999",
            "labels": { "role": "viewer" }
        },
        "rules": [{ "apiGroups": [""], "resources": ["pods"], "verbs": ["get", "list"] }]
    });

    let mut form = extract_edit_form("ClusterRole", &cluster_role);
    match &mut form {
        EditFormModel::MetadataFallback(meta) => {
            assert_eq!(meta.name, "cluster-viewer");
            assert_eq!(meta.namespace, None);
            meta.labels.push(KeyValueEntry {
                key: "zone".to_string(),
                value: "us-east-1a".to_string(),
            });
        }
        other => panic!("expected MetadataFallback, got {other:?}"),
    }

    let updated = apply_edit_form(&cluster_role, &form);
    assert_eq!(updated["metadata"]["resourceVersion"], "999");
    assert!(updated["metadata"].get("namespace").is_none());
    assert_eq!(updated["metadata"]["labels"]["zone"], "us-east-1a");
    assert_eq!(updated["rules"][0]["resources"][0], "pods");
}

#[test]
fn test_configmap_form_roundtrip_updates_data_labels_annotations() {
    let cm = json!({
        "apiVersion": "v1",
        "kind": "ConfigMap",
        "metadata": {
            "name": "app-cfg",
            "namespace": "default",
            "resourceVersion": "12",
            "labels": { "app": "web" }
        },
        "data": { "LOG_LEVEL": "info" }
    });

    let mut form = extract_edit_form("ConfigMap", &cm);
    match &mut form {
        EditFormModel::ConfigMap(values) => {
            assert_eq!(values.data.len(), 1);
            values.data[0].value = "debug".to_string();
            values.annotations.push(KeyValueEntry {
                key: "owner".to_string(),
                value: "platform".to_string(),
            });
        }
        other => panic!("expected ConfigMap, got {other:?}"),
    }

    let updated = apply_edit_form(&cm, &form);
    assert_eq!(updated["metadata"]["resourceVersion"], "12");
    assert_eq!(updated["data"]["LOG_LEVEL"], "debug");
    assert_eq!(updated["metadata"]["annotations"]["owner"], "platform");
}

#[test]
fn test_secret_form_decodes_base64_merges_string_data_and_reencodes_on_apply() {
    let secret = json!({
        "apiVersion": "v1",
        "kind": "Secret",
        "type": "Opaque",
        "metadata": {
            "name": "db-creds",
            "namespace": "default"
        },
        "data": {
            "username": BASE64_STANDARD.encode("admin"),
            "password": BASE64_STANDARD.encode("old-pass")
        },
        "stringData": {
            "password": "new-plain-password",
            "host": "db.internal"
        }
    });

    let mut form = extract_edit_form("Secret", &secret);
    match &mut form {
        EditFormModel::Secret(values) => {
            assert_eq!(values.secret_type, "Opaque");
            let username = values
                .data
                .iter()
                .find(|e| e.key == "username")
                .expect("username");
            assert_eq!(username.value, "admin");
            let password = values
                .data
                .iter()
                .find(|e| e.key == "password")
                .expect("password");
            assert_eq!(password.value, "new-plain-password");
            let host = values.data.iter().find(|e| e.key == "host").expect("host");
            assert_eq!(host.value, "db.internal");
            values.secret_type = "kubernetes.io/basic-auth".to_string();
        }
        other => panic!("expected Secret, got {other:?}"),
    }

    let updated = apply_edit_form(&secret, &form);
    assert_eq!(updated["type"], "kubernetes.io/basic-auth");
    assert!(updated.get("stringData").is_none());
    assert_eq!(
        updated["data"]["password"],
        BASE64_STANDARD.encode("new-plain-password")
    );
    assert_eq!(
        updated["data"]["host"],
        BASE64_STANDARD.encode("db.internal")
    );
}

#[test]
fn test_secret_form_preserves_binary_non_utf8_entries_without_double_encoding() {
    let binary_b64 = BASE64_STANDARD.encode([0xff_u8, 0xfe, 0x00, 0x01, 0x80]);
    let secret = json!({
        "apiVersion": "v1",
        "kind": "Secret",
        "type": "kubernetes.io/tls",
        "metadata": {
            "name": "tls-secret",
            "namespace": "default"
        },
        "data": {
            "cert.der": binary_b64,
            "note": BASE64_STANDARD.encode("hello")
        }
    });

    let mut form = extract_edit_form("Secret", &secret);
    match &mut form {
        EditFormModel::Secret(values) => {
            assert_eq!(values.data.len(), 1);
            assert_eq!(values.data[0].key, "note");
            assert_eq!(
                values.preserved_binary_data.get("cert.der"),
                Some(&binary_b64)
            );
            values.labels.push(KeyValueEntry {
                key: "env".to_string(),
                value: "prod".to_string(),
            });
        }
        other => panic!("expected Secret, got {other:?}"),
    }

    let updated = apply_edit_form(&secret, &form);
    assert_eq!(updated["data"]["cert.der"], binary_b64);
    assert_eq!(updated["data"]["note"], BASE64_STANDARD.encode("hello"));
    assert_eq!(updated["metadata"]["labels"]["env"], "prod");
}

#[test]
fn test_namespace_form_roundtrip_updates_finalizers_and_removes_empty_spec() {
    let ns = json!({
        "apiVersion": "v1",
        "kind": "Namespace",
        "metadata": { "name": "dev" },
        "spec": { "finalizers": ["kubernetes"] },
        "status": { "phase": "Active" }
    });

    let mut form = extract_edit_form("Namespace", &ns);
    match &mut form {
        EditFormModel::Namespace(values) => {
            assert_eq!(values.name, "dev");
            assert_eq!(values.status_phase, "Active");
            assert_eq!(values.finalizers, vec!["kubernetes"]);
            values.finalizers.clear();
        }
        other => panic!("expected Namespace, got {other:?}"),
    }

    let updated = apply_edit_form(&ns, &form);
    assert!(
        updated.get("spec").is_none(),
        "empty spec should be removed"
    );
    assert_eq!(updated["status"]["phase"], "Active");
}

#[test]
fn test_pv_pvc_and_storage_class_forms_enforce_mutability_and_default_class_annotation() {
    // PersistentVolume
    let pv = json!({
        "apiVersion": "v1",
        "kind": "PersistentVolume",
        "metadata": { "name": "pv-1", "namespace": "should-be-stripped" },
        "spec": {
            "capacity": { "storage": "10Gi" },
            "accessModes": ["ReadWriteOnce"],
            "persistentVolumeReclaimPolicy": "Retain",
            "hostPath": { "path": "/data" }
        }
    });
    let mut pv_form = extract_edit_form("PersistentVolume", &pv);
    match &mut pv_form {
        EditFormModel::PersistentVolume(v) => {
            assert!(v.source_summary.contains("/data"));
            v.capacity = "20Gi".to_string();
            v.reclaim_policy = "Delete".to_string();
        }
        other => panic!("expected PV, got {other:?}"),
    }
    let pv_updated = apply_edit_form(&pv, &pv_form);
    assert!(pv_updated["metadata"].get("namespace").is_none());
    assert_eq!(pv_updated["spec"]["capacity"]["storage"], "20Gi");
    assert_eq!(
        pv_updated["spec"]["persistentVolumeReclaimPolicy"],
        "Delete"
    );
    assert_eq!(pv_updated["spec"]["hostPath"]["path"], "/data");

    // PersistentVolumeClaim
    let pvc = json!({
        "apiVersion": "v1",
        "kind": "PersistentVolumeClaim",
        "metadata": { "name": "pvc-1", "namespace": "default" },
        "spec": {
            "accessModes": ["ReadWriteOnce"],
            "storageClassName": "gp3",
            "resources": { "requests": { "storage": "10Gi" } }
        }
    });
    let mut pvc_form = extract_edit_form("PersistentVolumeClaim", &pvc);
    match &mut pvc_form {
        EditFormModel::PersistentVolumeClaim(v) => {
            v.storage_request = "5Gi".to_string();
        }
        other => panic!("expected PVC, got {other:?}"),
    }
    assert!(
        validate_edit_form(&pvc_form).is_some(),
        "shrinking PVC must fail validation"
    );
    if let EditFormModel::PersistentVolumeClaim(v) = &mut pvc_form {
        v.storage_request = "15Gi".to_string();
    }
    assert!(validate_edit_form(&pvc_form).is_none());
    let pvc_updated = apply_edit_form(&pvc, &pvc_form);
    assert_eq!(
        pvc_updated["spec"]["resources"]["requests"]["storage"],
        "15Gi"
    );
    assert_eq!(pvc_updated["spec"]["storageClassName"], "gp3");

    // StorageClass
    let sc = json!({
        "apiVersion": "storage.k8s.io/v1",
        "kind": "StorageClass",
        "metadata": {
            "name": "fast",
            "annotations": {
                "storageclass.kubernetes.io/is-default-class": "true",
                "custom": "keep"
            }
        },
        "provisioner": "ebs.csi.aws.com",
        "allowVolumeExpansion": false
    });
    let mut sc_form = extract_edit_form("StorageClass", &sc);
    match &mut sc_form {
        EditFormModel::StorageClass(v) => {
            assert!(v.is_default_class);
            assert_eq!(v.annotations.len(), 1);
            assert_eq!(v.annotations[0].key, "custom");
            v.is_default_class = false;
            v.allow_volume_expansion = true;
            v.mount_options = vec!["noatime".to_string()];
        }
        other => panic!("expected StorageClass, got {other:?}"),
    }
    let sc_updated = apply_edit_form(&sc, &sc_form);
    assert!(sc_updated.get("spec").is_none());
    assert_eq!(sc_updated["allowVolumeExpansion"], true);
    assert_eq!(sc_updated["mountOptions"][0], "noatime");
    assert!(
        sc_updated["metadata"]["annotations"]
            .get(STORAGE_CLASS_DEFAULT_ANNOTATION)
            .is_none()
    );
    assert_eq!(sc_updated["metadata"]["annotations"]["custom"], "keep");
}

#[test]
fn test_transition_edit_mode_blocks_invalid_yaml_and_syncs_valid_yaml_to_form() {
    let cm = json!({
        "apiVersion": "v1",
        "kind": "ConfigMap",
        "metadata": { "name": "cfg", "namespace": "default" },
        "data": { "k": "v1" }
    });

    let to_yaml = transition_edit_mode(EditMode::Yaml, "ConfigMap", &cm, "")
        .expect("form to yaml should succeed");
    assert_eq!(to_yaml.mode, EditMode::Yaml);
    assert!(to_yaml.yaml_content.contains("k: v1"));

    let invalid = transition_edit_mode(EditMode::Form, "ConfigMap", &cm, "data: [broken");
    assert!(invalid.is_err());

    let edited_yaml = "apiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: cfg\n  namespace: default\n  resourceVersion: '77'\ndata:\n  k: v2\n";
    let to_form = transition_edit_mode(EditMode::Form, "ConfigMap", &cm, edited_yaml)
        .expect("valid yaml to form should succeed");
    assert_eq!(to_form.mode, EditMode::Form);
    assert_eq!(to_form.raw_data["metadata"]["resourceVersion"], "77");
    match to_form.form_model {
        Some(EditFormModel::ConfigMap(v)) => {
            assert_eq!(v.data[0].value, "v2");
        }
        other => panic!("expected ConfigMap form model, got {other:?}"),
    }
}

#[test]
fn test_strip_generated_fields_hides_server_metadata_and_status_while_merge_restores_them() {
    let full = json!({
        "apiVersion": "v1",
        "kind": "ConfigMap",
        "metadata": {
            "name": "cfg",
            "namespace": "default",
            "uid": "abc-123",
            "resourceVersion": "42",
            "generation": 3,
            "creationTimestamp": "2026-01-01T00:00:00Z",
            "deletionTimestamp": "2026-01-02T00:00:00Z",
            "deletionGracePeriodSeconds": 30,
            "selfLink": "/api/v1/namespaces/default/configmaps/cfg",
            "managedFields": [{ "manager": "kubectl" }],
            "ownerReferences": [{ "kind": "Deployment", "name": "web" }],
            "labels": { "app": "web" }
        },
        "data": { "k": "v1" },
        "status": { "phase": "Active" }
    });

    let editable_yaml = format_editable_resource_yaml(&full).expect("editable yaml");
    assert!(editable_yaml.contains("name: cfg"));
    assert!(editable_yaml.contains("app: web"));
    assert!(editable_yaml.contains("k: v1"));
    for hidden in [
        "uid:",
        "resourceVersion:",
        "generation:",
        "creationTimestamp:",
        "deletionTimestamp:",
        "deletionGracePeriodSeconds:",
        "selfLink:",
        "managedFields:",
        "ownerReferences:",
        "status:",
    ] {
        assert!(
            !editable_yaml.contains(hidden),
            "generated field `{hidden}` must be hidden from editable YAML:\n{editable_yaml}"
        );
    }

    let edited =
        parse_resource_yaml(&editable_yaml.replace("k: v1", "k: v2")).expect("parse edited yaml");
    let merged = merge_preserved_server_fields(&edited, &full);
    assert_eq!(merged["data"]["k"], "v2");
    assert_eq!(merged["metadata"]["resourceVersion"], "42");
    assert_eq!(merged["metadata"]["uid"], "abc-123");
    assert_eq!(merged["metadata"]["ownerReferences"][0]["name"], "web");
    assert_eq!(merged["status"]["phase"], "Active");
}

#[test]
fn test_workload_validators_k8s_names_labels_paths_ports_cron_and_rollout_quantities() {
    // RFC 1123 names (max 253 chars, lowercase alphanumeric, '-' or '.')
    assert!(is_valid_k8s_name("my-service.default"));
    assert!(is_valid_k8s_name("a"));
    assert!(!is_valid_k8s_name(""));
    assert!(!is_valid_k8s_name("My-Service"));
    assert!(!is_valid_k8s_name("-bad-start"));
    assert!(!is_valid_k8s_name("bad-end-"));
    assert!(!is_valid_k8s_name(&"a".repeat(254)));

    // RFC 1123 labels (max 63 chars, lowercase alphanumeric or '-')
    assert!(is_valid_k8s_label("web-app"));
    assert!(is_valid_k8s_label(&"a".repeat(63)));
    assert!(!is_valid_k8s_label(""));
    assert!(!is_valid_k8s_label(&"a".repeat(64)));
    assert!(!is_valid_k8s_label("web.app"));
    assert!(!is_valid_k8s_label("WebApp"));

    // Paths (empty or starts with '/')
    assert!(is_valid_path(""));
    assert!(is_valid_path("/app"));
    assert!(!is_valid_path("app"));

    // Ports (1..=65535)
    assert!(is_valid_port("80"));
    assert!(is_valid_port("65535"));
    assert!(!is_valid_port("0"));
    assert!(!is_valid_port("65536"));
    assert!(!is_valid_port("abc"));

    // Cron expressions
    assert!(is_valid_cron("*/5 * * * *"));
    assert!(is_valid_cron("0 9 * * MON-FRI"));
    assert!(is_valid_cron("@daily"));
    assert!(is_valid_cron("@hourly"));
    assert!(!is_valid_cron(""));
    assert!(!is_valid_cron("invalid"));
    assert!(!is_valid_cron("* * * *"));

    // Rollout quantities (maxUnavailable / maxSurge)
    assert!(is_valid_max_unavailable("25%"));
    assert!(is_valid_max_unavailable("1"));
    assert!(is_valid_max_unavailable("0%"));
    assert!(is_valid_max_unavailable(""));
    assert!(!is_valid_max_unavailable("101%"));
    assert!(!is_valid_max_unavailable("-1"));
    assert!(!is_valid_max_unavailable("abc"));

    assert!(is_valid_max_surge("25%"));
    assert!(is_valid_max_surge("1"));
    assert!(is_valid_max_surge("0%"));
    assert!(!is_valid_max_surge("150%"));
    assert!(!is_valid_max_surge("-2"));
}

#[test]
fn test_deployment_extract_apply_preserves_unmanaged_fields_and_roundtrips_containers() {
    let deploy = json!({
        "apiVersion": "apps/v1",
        "kind": "Deployment",
        "metadata": {
            "name": "web",
            "namespace": "prod",
            "uid": "dep-uid",
            "resourceVersion": "101",
            "labels": { "app": "web" },
            "annotations": { "deploy.io/note": "blue" }
        },
        "spec": {
            "replicas": 3,
            "paused": false,
            "minReadySeconds": 5,
            "revisionHistoryLimit": 10,
            "progressDeadlineSeconds": 600,
            "strategy": {
                "type": "RollingUpdate",
                "rollingUpdate": { "maxSurge": "25%", "maxUnavailable": 1 }
            },
            "selector": { "matchLabels": { "app": "web" } },
            "template": {
                "metadata": {
                    "labels": { "app": "web" },
                    "annotations": { "prometheus.io/scrape": "true" }
                },
                "spec": {
                    "serviceAccountName": "web-sa",
                    "restartPolicy": "Always",
                    "terminationGracePeriodSeconds": 30,
                    "volumes": [{ "name": "cfg", "configMap": { "name": "web-cfg" } }],
                    "containers": [{
                        "name": "nginx",
                        "image": "nginx:1.25",
                        "imagePullPolicy": "IfNotPresent",
                        "workingDir": "/app",
                        "command": ["/bin/sh"],
                        "args": ["-c", "nginx -g 'daemon off;'"],
                        "env": [
                            { "name": "LOG_LEVEL", "value": "info" },
                            { "name": "API_KEY", "valueFrom": { "secretKeyRef": { "name": "api-sec", "key": "key" } } }
                        ],
                        "envFrom": [
                            { "configMapRef": { "name": "shared-cfg" }, "prefix": "CFG_" }
                        ],
                        "ports": [{ "name": "http", "containerPort": 80, "protocol": "TCP" }],
                        "resources": {
                            "requests": { "cpu": "100m", "memory": "128Mi" },
                            "limits": { "cpu": "500m", "memory": "256Mi" }
                        },
                        "volumeMounts": [{ "name": "cfg", "mountPath": "/etc/nginx" }]
                    }]
                }
            }
        },
        "status": { "availableReplicas": 3 }
    });

    let mut form = extract_edit_form("Deployment", &deploy);
    match &mut form {
        EditFormModel::Deployment(v) => {
            assert_eq!(v.replicas, "3");
            assert_eq!(v.strategy_type, "RollingUpdate");
            assert_eq!(v.max_surge, "25%");
            assert_eq!(v.max_unavailable, "1");
            assert_eq!(v.pod_spec.containers.len(), 1);
            let c = &mut v.pod_spec.containers[0];
            assert_eq!(c.name, "nginx");
            assert_eq!(c.environments.len(), 3);
            assert_eq!(c.ports.len(), 1);
            v.replicas = "5".to_string();
            c.image = "nginx:1.27".to_string();
            c.resources.cpu_limit = "1000m".to_string();
            c.ports.push(ContainerPortEntry {
                name: "metrics".to_string(),
                container_port: "9090".to_string(),
                protocol: "TCP".to_string(),
            });
        }
        other => panic!("expected Deployment, got {other:?}"),
    }

    assert!(validate_edit_form(&form).is_none());
    let updated = apply_edit_form(&deploy, &form);
    assert_eq!(updated["metadata"]["resourceVersion"], "101");
    assert_eq!(updated["metadata"]["uid"], "dep-uid");
    assert_eq!(updated["status"]["availableReplicas"], 3);
    assert_eq!(updated["spec"]["replicas"], 5);
    assert_eq!(
        updated["spec"]["template"]["spec"]["volumes"][0]["name"],
        "cfg"
    );
    assert_eq!(
        updated["spec"]["template"]["spec"]["containers"][0]["image"],
        "nginx:1.27"
    );
    assert_eq!(
        updated["spec"]["template"]["spec"]["containers"][0]["resources"]["limits"]["cpu"],
        "1000m"
    );
    assert_eq!(
        updated["spec"]["template"]["spec"]["containers"][0]["ports"][1]["containerPort"],
        9090
    );
    assert_eq!(
        updated["spec"]["template"]["spec"]["containers"][0]["volumeMounts"][0]["mountPath"],
        "/etc/nginx"
    );
}

#[test]
fn test_statefulset_daemonset_replicaset_extract_apply_roundtrip() {
    // StatefulSet
    let sts = json!({
        "apiVersion": "apps/v1",
        "kind": "StatefulSet",
        "metadata": { "name": "db", "namespace": "data" },
        "spec": {
            "replicas": 3,
            "serviceName": "db-headless",
            "podManagementPolicy": "Parallel",
            "updateStrategy": { "type": "RollingUpdate", "rollingUpdate": { "partition": 1, "maxUnavailable": "1" } },
            "volumeClaimTemplates": [{
                "metadata": { "name": "data" },
                "spec": { "accessModes": ["ReadWriteOnce"], "storageClassName": "gp3", "resources": { "requests": { "storage": "20Gi" } } }
            }],
            "template": { "spec": { "containers": [{ "name": "postgres", "image": "postgres:16" }] } }
        }
    });
    let mut sts_form = extract_edit_form("StatefulSet", &sts);
    match &mut sts_form {
        EditFormModel::StatefulSet(v) => {
            assert_eq!(v.service_name, "db-headless");
            assert_eq!(v.pod_management_policy, "Parallel");
            assert_eq!(v.partition, "1");
            assert_eq!(v.volume_claim_summaries.len(), 1);
            assert!(v.volume_claim_summaries[0].contains("data"));
            assert!(v.volume_claim_summaries[0].contains("20Gi"));
            v.replicas = "4".to_string();
        }
        other => panic!("expected StatefulSet, got {other:?}"),
    }
    let sts_updated = apply_edit_form(&sts, &sts_form);
    assert_eq!(sts_updated["spec"]["replicas"], 4);
    assert_eq!(
        sts_updated["spec"]["volumeClaimTemplates"][0]["metadata"]["name"],
        "data"
    );

    // DaemonSet
    let ds = json!({
        "apiVersion": "apps/v1",
        "kind": "DaemonSet",
        "metadata": { "name": "agent", "namespace": "kube-system" },
        "spec": {
            "updateStrategy": { "type": "RollingUpdate", "rollingUpdate": { "maxUnavailable": "1", "maxSurge": "0" } },
            "template": { "spec": { "hostNetwork": true, "containers": [{ "name": "agent", "image": "agent:v1" }] } }
        }
    });
    let mut ds_form = extract_edit_form("DaemonSet", &ds);
    match &mut ds_form {
        EditFormModel::DaemonSet(v) => {
            assert!(v.pod_spec.host_network);
            v.max_surge = "25%".to_string();
        }
        other => panic!("expected DaemonSet, got {other:?}"),
    }
    let ds_updated = apply_edit_form(&ds, &ds_form);
    assert_eq!(
        ds_updated["spec"]["updateStrategy"]["rollingUpdate"]["maxSurge"],
        "25%"
    );
    assert_eq!(ds_updated["spec"]["template"]["spec"]["hostNetwork"], true);

    // ReplicaSet
    let rs = json!({
        "apiVersion": "apps/v1",
        "kind": "ReplicaSet",
        "metadata": { "name": "rs-web", "namespace": "default" },
        "spec": {
            "replicas": 2,
            "minReadySeconds": 10,
            "template": { "spec": { "containers": [{ "name": "app", "image": "app:1.0" }] } }
        }
    });
    let mut rs_form = extract_edit_form("ReplicaSet", &rs);
    match &mut rs_form {
        EditFormModel::ReplicaSet(v) => {
            assert_eq!(v.replicas, "2");
            v.replicas = "6".to_string();
        }
        other => panic!("expected ReplicaSet, got {other:?}"),
    }
    let rs_updated = apply_edit_form(&rs, &rs_form);
    assert_eq!(rs_updated["spec"]["replicas"], 6);
}

#[test]
fn test_job_cronjob_pod_extract_apply_and_validation_errors() {
    // Job
    let job = json!({
        "apiVersion": "batch/v1",
        "kind": "Job",
        "metadata": { "name": "migrate", "namespace": "default" },
        "spec": {
            "completions": 1,
            "parallelism": 1,
            "backoffLimit": 4,
            "completionMode": "NonIndexed",
            "template": { "spec": { "restartPolicy": "Never", "containers": [{ "name": "job", "image": "busybox" }] } }
        }
    });
    let mut job_form = extract_edit_form("Job", &job);
    assert!(validate_edit_form(&job_form).is_none());
    if let EditFormModel::Job(ref mut v) = job_form {
        v.pod_spec.containers[0].working_dir = "relative/path".to_string();
    }
    assert!(validate_edit_form(&job_form).is_some());

    // CronJob
    let cj = json!({
        "apiVersion": "batch/v1",
        "kind": "CronJob",
        "metadata": { "name": "nightly", "namespace": "default" },
        "spec": {
            "schedule": "0 2 * * *",
            "concurrencyPolicy": "Forbid",
            "successfulJobsHistoryLimit": 3,
            "failedJobsHistoryLimit": 1,
            "jobTemplate": {
                "spec": {
                    "template": {
                        "spec": { "restartPolicy": "OnFailure", "containers": [{ "name": "cron", "image": "alpine" }] }
                    }
                }
            }
        }
    });
    let mut cj_form = extract_edit_form("CronJob", &cj);
    assert!(validate_edit_form(&cj_form).is_none());
    if let EditFormModel::CronJob(ref mut v) = cj_form {
        v.schedule = "bad-cron".to_string();
    }
    assert!(validate_edit_form(&cj_form).is_some());
    if let EditFormModel::CronJob(ref mut v) = cj_form {
        v.schedule = "@daily".to_string();
        v.suspend = true;
    }
    assert!(validate_edit_form(&cj_form).is_none());
    let cj_updated = apply_edit_form(&cj, &cj_form);
    assert_eq!(cj_updated["spec"]["schedule"], "@daily");
    assert_eq!(cj_updated["spec"]["suspend"], true);

    // Pod
    let pod = json!({
        "apiVersion": "v1",
        "kind": "Pod",
        "metadata": { "name": "debug-pod", "namespace": "default", "labels": { "env": "dev" } },
        "spec": {
            "restartPolicy": "Always",
            "containers": [{ "name": "debug", "image": "alpine:latest", "ports": [{ "containerPort": 8080, "protocol": "TCP" }] }]
        }
    });
    let mut pod_form = extract_edit_form("Pod", &pod);
    assert!(validate_edit_form(&pod_form).is_none());
    if let EditFormModel::Pod(ref mut v) = pod_form {
        v.pod_spec.containers[0].ports[0].container_port = "99999".to_string();
    }
    assert!(validate_edit_form(&pod_form).is_some());
    if let EditFormModel::Pod(ref mut v) = pod_form {
        v.pod_spec.containers[0].name = "INVALID_NAME".to_string();
    }
    assert!(validate_edit_form(&pod_form).is_some());

    // Empty image and incomplete env entries must fail validation
    let mut env_pod = extract_edit_form("Pod", &pod);
    if let EditFormModel::Pod(ref mut v) = env_pod {
        v.pod_spec.containers[0].image = "   ".to_string();
    }
    assert!(validate_edit_form(&env_pod).is_some());

    let mut env_pod2 = extract_edit_form("Pod", &pod);
    if let EditFormModel::Pod(ref mut v) = env_pod2 {
        v.pod_spec.containers[0]
            .environments
            .push(ContainerEnvEntry {
                source_type: EnvSourceType::ConfigMapKey,
                name: "DB_HOST".to_string(),
                ref_name: "cfg".to_string(),
                ref_key: "".to_string(),
                ..Default::default()
            });
    }
    assert!(validate_edit_form(&env_pod2).is_some());
}

#[test]
fn test_pod_spec_preserves_extended_resources_and_matches_containers_by_name() {
    let deployment = json!({
        "apiVersion": "apps/v1",
        "kind": "Deployment",
        "metadata": { "name": "gpu-app", "namespace": "default" },
        "spec": {
            "replicas": 1,
            "selector": { "matchLabels": { "app": "gpu-app" } },
            "template": {
                "metadata": { "labels": { "app": "gpu-app" } },
                "spec": {
                    "containers": [
                        {
                            "name": "app",
                            "image": "nginx:1.25",
                            "volumeMounts": [{ "name": "data", "mountPath": "/data" }]
                        },
                        {
                            "name": "sidecar",
                            "image": "busybox:1.36",
                            "volumeMounts": [{ "name": "logs", "mountPath": "/logs" }],
                            "resources": {
                                "requests": { "cpu": "100m", "ephemeral-storage": "512Mi" },
                                "limits": { "cpu": "1", "nvidia.com/gpu": "1", "ephemeral-storage": "2Gi" }
                            }
                        }
                    ]
                }
            }
        }
    });

    let mut form = extract_edit_form("Deployment", &deployment);
    if let EditFormModel::Deployment(ref mut dep) = form {
        dep.pod_spec.containers.remove(0);
        dep.pod_spec.containers[0].resources.cpu_request.clear();
        dep.pod_spec.containers[0].resources.cpu_limit.clear();
    } else {
        panic!("expected Deployment form");
    }

    let updated = apply_edit_form(&deployment, &form);
    let containers = updated["spec"]["template"]["spec"]["containers"]
        .as_array()
        .expect("containers array");
    assert_eq!(containers.len(), 1);
    assert_eq!(containers[0]["name"], "sidecar");
    assert_eq!(containers[0]["volumeMounts"][0]["mountPath"], "/logs");
    assert_eq!(
        containers[0]["resources"]["requests"]["ephemeral-storage"],
        "512Mi"
    );
    assert!(containers[0]["resources"]["requests"].get("cpu").is_none());
    assert_eq!(containers[0]["resources"]["limits"]["nvidia.com/gpu"], "1");
    assert_eq!(
        containers[0]["resources"]["limits"]["ephemeral-storage"],
        "2Gi"
    );
    assert!(containers[0]["resources"]["limits"].get("cpu").is_none());
}
