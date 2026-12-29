use serde_json::{Value, json};

fn normalized_namespace(namespace: Option<&str>) -> &str {
    namespace
        .map(str::trim)
        .filter(|ns| !ns.is_empty())
        .unwrap_or("default")
}

fn starter_container(name: &str, image: &str) -> Value {
    json!({
        "name": name,
        "image": image,
        "imagePullPolicy": "IfNotPresent"
    })
}

pub fn default_resource_manifest(kind: &str, namespace: Option<&str>) -> Option<Value> {
    let ns = normalized_namespace(namespace);

    match kind {
        "Pod" => Some(json!({
            "apiVersion": "v1",
            "kind": "Pod",
            "metadata": {
                "name": "",
                "namespace": ns
            },
            "spec": {
                "restartPolicy": "Always",
                "containers": [starter_container("app", "nginx:latest")]
            }
        })),
        "Deployment" => Some(json!({
            "apiVersion": "apps/v1",
            "kind": "Deployment",
            "metadata": {
                "name": "",
                "namespace": ns,
                "labels": { "app": "app" }
            },
            "spec": {
                "replicas": 1,
                "selector": { "matchLabels": { "app": "app" } },
                "template": {
                    "metadata": { "labels": { "app": "app" } },
                    "spec": {
                        "containers": [starter_container("app", "nginx:latest")]
                    }
                }
            }
        })),
        "StatefulSet" => Some(json!({
            "apiVersion": "apps/v1",
            "kind": "StatefulSet",
            "metadata": {
                "name": "",
                "namespace": ns,
                "labels": { "app": "app" }
            },
            "spec": {
                "serviceName": "app",
                "replicas": 1,
                "selector": { "matchLabels": { "app": "app" } },
                "template": {
                    "metadata": { "labels": { "app": "app" } },
                    "spec": {
                        "containers": [starter_container("app", "nginx:latest")]
                    }
                }
            }
        })),
        "DaemonSet" => Some(json!({
            "apiVersion": "apps/v1",
            "kind": "DaemonSet",
            "metadata": {
                "name": "",
                "namespace": ns,
                "labels": { "app": "app" }
            },
            "spec": {
                "selector": { "matchLabels": { "app": "app" } },
                "template": {
                    "metadata": { "labels": { "app": "app" } },
                    "spec": {
                        "containers": [starter_container("app", "nginx:latest")]
                    }
                }
            }
        })),
        "ReplicaSet" => Some(json!({
            "apiVersion": "apps/v1",
            "kind": "ReplicaSet",
            "metadata": {
                "name": "",
                "namespace": ns,
                "labels": { "app": "app" }
            },
            "spec": {
                "replicas": 1,
                "selector": { "matchLabels": { "app": "app" } },
                "template": {
                    "metadata": { "labels": { "app": "app" } },
                    "spec": {
                        "containers": [starter_container("app", "nginx:latest")]
                    }
                }
            }
        })),
        "Job" => Some(json!({
            "apiVersion": "batch/v1",
            "kind": "Job",
            "metadata": {
                "name": "",
                "namespace": ns
            },
            "spec": {
                "backoffLimit": 4,
                "template": {
                    "spec": {
                        "restartPolicy": "Never",
                        "containers": [{
                            "name": "job",
                            "image": "busybox:latest",
                            "imagePullPolicy": "IfNotPresent",
                            "command": ["echo", "hello"]
                        }]
                    }
                }
            }
        })),
        "CronJob" => Some(json!({
            "apiVersion": "batch/v1",
            "kind": "CronJob",
            "metadata": {
                "name": "",
                "namespace": ns
            },
            "spec": {
                "schedule": "*/5 * * * *",
                "concurrencyPolicy": "Allow",
                "jobTemplate": {
                    "spec": {
                        "template": {
                            "spec": {
                                "restartPolicy": "OnFailure",
                                "containers": [{
                                    "name": "cronjob",
                                    "image": "busybox:latest",
                                    "imagePullPolicy": "IfNotPresent",
                                    "command": ["echo", "hello"]
                                }]
                            }
                        }
                    }
                }
            }
        })),
        "Service" => Some(json!({
            "apiVersion": "v1",
            "kind": "Service",
            "metadata": {
                "name": "",
                "namespace": ns
            },
            "spec": {
                "type": "ClusterIP",
                "selector": { "app": "app" },
                "ports": [{
                    "name": "http",
                    "port": 80,
                    "targetPort": 80,
                    "protocol": "TCP"
                }]
            }
        })),
        "Ingress" => Some(json!({
            "apiVersion": "networking.k8s.io/v1",
            "kind": "Ingress",
            "metadata": {
                "name": "",
                "namespace": ns
            },
            "spec": {
                "rules": [{
                    "host": "example.local",
                    "http": {
                        "paths": [{
                            "path": "/",
                            "pathType": "Prefix",
                            "backend": {
                                "service": {
                                    "name": "app",
                                    "port": { "number": 80 }
                                }
                            }
                        }]
                    }
                }]
            }
        })),
        "NetworkPolicy" => Some(json!({
            "apiVersion": "networking.k8s.io/v1",
            "kind": "NetworkPolicy",
            "metadata": {
                "name": "",
                "namespace": ns
            },
            "spec": {
                "podSelector": {},
                "policyTypes": ["Ingress"]
            }
        })),
        "HorizontalPodAutoscaler" => Some(json!({
            "apiVersion": "autoscaling/v2",
            "kind": "HorizontalPodAutoscaler",
            "metadata": {
                "name": "",
                "namespace": ns
            },
            "spec": {
                "scaleTargetRef": {
                    "apiVersion": "apps/v1",
                    "kind": "Deployment",
                    "name": "app"
                },
                "minReplicas": 1,
                "maxReplicas": 5,
                "metrics": [{
                    "type": "Resource",
                    "resource": {
                        "name": "cpu",
                        "target": {
                            "type": "Utilization",
                            "averageUtilization": 80
                        }
                    }
                }]
            }
        })),
        "ConfigMap" => Some(json!({
            "apiVersion": "v1",
            "kind": "ConfigMap",
            "metadata": {
                "name": "",
                "namespace": ns
            },
            "data": {}
        })),
        "Secret" => Some(json!({
            "apiVersion": "v1",
            "kind": "Secret",
            "metadata": {
                "name": "",
                "namespace": ns
            },
            "type": "Opaque",
            "data": {}
        })),
        "PersistentVolumeClaim" => Some(json!({
            "apiVersion": "v1",
            "kind": "PersistentVolumeClaim",
            "metadata": {
                "name": "",
                "namespace": ns
            },
            "spec": {
                "accessModes": ["ReadWriteOnce"],
                "resources": {
                    "requests": { "storage": "1Gi" }
                }
            }
        })),
        "ResourceQuota" => Some(json!({
            "apiVersion": "v1",
            "kind": "ResourceQuota",
            "metadata": {
                "name": "",
                "namespace": ns
            },
            "spec": {
                "hard": { "pods": "10" }
            }
        })),
        "LimitRange" => Some(json!({
            "apiVersion": "v1",
            "kind": "LimitRange",
            "metadata": {
                "name": "",
                "namespace": ns
            },
            "spec": {
                "limits": [{
                    "type": "Container",
                    "default": { "cpu": "500m", "memory": "256Mi" },
                    "defaultRequest": { "cpu": "100m", "memory": "128Mi" }
                }]
            }
        })),
        "PersistentVolume" => Some(json!({
            "apiVersion": "v1",
            "kind": "PersistentVolume",
            "metadata": {
                "name": ""
            },
            "spec": {
                "capacity": { "storage": "10Gi" },
                "accessModes": ["ReadWriteOnce"],
                "persistentVolumeReclaimPolicy": "Retain",
                "hostPath": { "path": "/mnt/data" }
            }
        })),
        "StorageClass" => Some(json!({
            "apiVersion": "storage.k8s.io/v1",
            "kind": "StorageClass",
            "metadata": {
                "name": ""
            },
            "provisioner": "kubernetes.io/no-provisioner",
            "reclaimPolicy": "Delete",
            "volumeBindingMode": "Immediate"
        })),
        "Namespace" => Some(json!({
            "apiVersion": "v1",
            "kind": "Namespace",
            "metadata": {
                "name": ""
            }
        })),
        "MutatingWebhookConfiguration" => Some(json!({
            "apiVersion": "admissionregistration.k8s.io/v1",
            "kind": "MutatingWebhookConfiguration",
            "metadata": {
                "name": ""
            },
            "webhooks": []
        })),
        "ValidatingWebhookConfiguration" => Some(json!({
            "apiVersion": "admissionregistration.k8s.io/v1",
            "kind": "ValidatingWebhookConfiguration",
            "metadata": {
                "name": ""
            },
            "webhooks": []
        })),
        "ServiceAccount" => Some(json!({
            "apiVersion": "v1",
            "kind": "ServiceAccount",
            "metadata": {
                "name": "",
                "namespace": ns
            }
        })),
        "Role" => Some(json!({
            "apiVersion": "rbac.authorization.k8s.io/v1",
            "kind": "Role",
            "metadata": {
                "name": "",
                "namespace": ns
            },
            "rules": [{
                "apiGroups": [""],
                "resources": ["pods"],
                "verbs": ["get", "list", "watch"]
            }]
        })),
        "RoleBinding" => Some(json!({
            "apiVersion": "rbac.authorization.k8s.io/v1",
            "kind": "RoleBinding",
            "metadata": {
                "name": "",
                "namespace": ns
            },
            "subjects": [{
                "kind": "ServiceAccount",
                "name": "default",
                "namespace": ns
            }],
            "roleRef": {
                "apiGroup": "rbac.authorization.k8s.io",
                "kind": "Role",
                "name": "pod-reader"
            }
        })),
        "ClusterRole" => Some(json!({
            "apiVersion": "rbac.authorization.k8s.io/v1",
            "kind": "ClusterRole",
            "metadata": {
                "name": ""
            },
            "rules": [{
                "apiGroups": [""],
                "resources": ["pods"],
                "verbs": ["get", "list", "watch"]
            }]
        })),
        "ClusterRoleBinding" => Some(json!({
            "apiVersion": "rbac.authorization.k8s.io/v1",
            "kind": "ClusterRoleBinding",
            "metadata": {
                "name": ""
            },
            "subjects": [{
                "kind": "ServiceAccount",
                "name": "default",
                "namespace": ns
            }],
            "roleRef": {
                "apiGroup": "rbac.authorization.k8s.io",
                "kind": "ClusterRole",
                "name": "view"
            }
        })),
        _ => None,
    }
}

#[cfg(test)]
#[path = "../../tests/edit_forms_templates.rs"]
mod tests;
