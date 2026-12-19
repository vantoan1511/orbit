use orbit_core::kubernetes::edit_forms::{EditFormModel, extract_edit_form};
use orbit_core::kubernetes::raw::format_raw_resource_yaml;
use serde_json::json;

use crate::navigation::EditTabTarget;
use crate::views::edit::{
    EditFormSubTab, EditSessionState, apply_input_value_to_form, collect_form_input_specs,
};

fn target(kind: &str, ns: Option<&str>, name: &str) -> EditTabTarget {
    EditTabTarget::new_edit(kind, ns.map(ToOwned::to_owned), name)
}

#[test]
fn test_service_and_ingress_initial_sub_tab_is_general() {
    for kind in ["Service", "Ingress", "Node", "HorizontalPodAutoscaler"] {
        let session = EditSessionState::new(target(kind, Some("default"), "res"), 1);
        assert_eq!(
            session.active_sub_tab,
            EditFormSubTab::General,
            "kind {kind} should start on General sub-tab"
        );
    }
}

#[test]
fn test_service_input_specs_and_apply_input_value_round_trip() {
    let raw = json!({
        "apiVersion": "v1",
        "kind": "Service",
        "metadata": {
            "name": "web",
            "namespace": "default",
            "labels": { "app": "web" }
        },
        "spec": {
            "type": "LoadBalancer",
            "clusterIP": "10.96.0.10",
            "loadBalancerIP": "203.0.113.10",
            "externalIPs": ["198.51.100.1"],
            "sessionAffinity": "ClientIP",
            "sessionAffinityConfig": { "clientIP": { "timeoutSeconds": 3600 } },
            "selector": { "app": "web" },
            "ports": [{ "name": "http", "protocol": "TCP", "port": 80, "targetPort": 8080, "nodePort": 30080, "appProtocol": "http" }]
        }
    });

    let mut form = extract_edit_form("Service", &raw);
    let specs = collect_form_input_specs(&form);
    assert!(
        specs
            .iter()
            .any(|(id, val, _)| id == "svc:cluster_ip" && val == "10.96.0.10")
    );
    assert!(
        specs
            .iter()
            .any(|(id, val, _)| id == "list:external_ips:0" && val == "198.51.100.1")
    );
    assert!(
        specs
            .iter()
            .any(|(id, val, _)| id == "kv:selector:0:key" && val == "app")
    );
    assert!(
        specs
            .iter()
            .any(|(id, val, _)| id == "svcport:0:port" && val == "80")
    );

    apply_input_value_to_form(
        &mut form,
        "svc:load_balancer_ip",
        "203.0.113.99".to_string(),
    );
    apply_input_value_to_form(&mut form, "list:external_ips:0", "198.51.100.9".to_string());
    apply_input_value_to_form(&mut form, "kv:selector:0:value", "frontend".to_string());
    apply_input_value_to_form(&mut form, "svcport:0:target_port", "9090".to_string());
    apply_input_value_to_form(&mut form, "kv:labels:0:value", "web-v2".to_string());

    match form {
        EditFormModel::Service(v) => {
            assert_eq!(v.load_balancer_ip, "203.0.113.99");
            assert_eq!(v.external_ips[0], "198.51.100.9");
            assert_eq!(v.selector[0].value, "frontend");
            assert_eq!(v.ports[0].target_port, "9090");
            assert_eq!(v.labels[0].value, "web-v2");
        }
        other => panic!("expected Service, got {other:?}"),
    }
}

#[test]
fn test_ingress_input_specs_and_apply_input_value_round_trip() {
    let raw = json!({
        "apiVersion": "networking.k8s.io/v1",
        "kind": "Ingress",
        "metadata": { "name": "web-ing", "namespace": "default", "labels": { "tier": "edge" } },
        "spec": {
            "ingressClassName": "nginx",
            "defaultBackend": { "service": { "name": "default-svc", "port": { "number": 80 } } },
            "rules": [{
                "host": "app.example.com",
                "http": {
                    "paths": [{
                        "path": "/api",
                        "pathType": "Prefix",
                        "backend": { "service": { "name": "api-svc", "port": { "name": "http" } } }
                    }]
                }
            }],
            "tls": [{ "secretName": "tls-sec", "hosts": ["app.example.com"] }]
        }
    });

    let mut form = extract_edit_form("Ingress", &raw);
    let specs = collect_form_input_specs(&form);
    assert!(
        specs
            .iter()
            .any(|(id, val, _)| id == "ing:class_name" && val == "nginx")
    );
    assert!(
        specs
            .iter()
            .any(|(id, val, _)| id == "ingrule:0:host" && val == "app.example.com")
    );
    assert!(
        specs
            .iter()
            .any(|(id, val, _)| id == "ingpath:0:0:path" && val == "/api")
    );
    assert!(
        specs
            .iter()
            .any(|(id, val, _)| id == "ingtls:0:secret_name" && val == "tls-sec")
    );

    apply_input_value_to_form(&mut form, "ing:class_name", "traefik".to_string());
    apply_input_value_to_form(&mut form, "ingrule:0:host", "*.example.com".to_string());
    apply_input_value_to_form(&mut form, "ingpath:0:0:service_port", "8080".to_string());
    apply_input_value_to_form(&mut form, "ingtls:0:hosts", "*.example.com".to_string());

    match form {
        EditFormModel::Ingress(v) => {
            assert_eq!(v.ingress_class_name, "traefik");
            assert_eq!(v.rules[0].host, "*.example.com");
            assert_eq!(v.rules[0].paths[0].service_port, "8080");
            assert_eq!(v.tls[0].hosts, "*.example.com");
        }
        other => panic!("expected Ingress, got {other:?}"),
    }
}

#[test]
fn test_node_input_specs_and_apply_input_value_round_trip() {
    let raw = json!({
        "apiVersion": "v1",
        "kind": "Node",
        "metadata": { "name": "worker-01", "labels": { "role": "worker" } },
        "spec": {
            "podCIDR": "10.244.0.0/24",
            "unschedulable": false,
            "taints": [{ "key": "dedicated", "value": "gpu", "effect": "NoSchedule" }]
        }
    });

    let mut session = EditSessionState::new(target("Node", None, "worker-01"), 1);
    let yaml = format_raw_resource_yaml(&raw).expect("node yaml");
    assert!(session.apply_loaded(1, raw, yaml));
    assert!(matches!(session.form_model, Some(EditFormModel::Node(_))));

    let form = session.form_model.as_mut().expect("node form");
    let specs = collect_form_input_specs(form);
    assert!(
        specs
            .iter()
            .any(|(id, val, _)| id == "nodetaint:0:key" && val == "dedicated")
    );
    assert!(
        specs
            .iter()
            .any(|(id, val, _)| id == "kv:labels:0:key" && val == "role")
    );

    apply_input_value_to_form(form, "nodetaint:0:value", "a100".to_string());
    apply_input_value_to_form(form, "kv:labels:0:value", "gpu-worker".to_string());

    match form {
        EditFormModel::Node(v) => {
            assert_eq!(v.taints[0].value, "a100");
            assert_eq!(v.labels[0].value, "gpu-worker");
        }
        other => panic!("expected Node, got {other:?}"),
    }
}

#[test]
fn test_hpa_input_specs_and_apply_input_value_round_trip() {
    let raw = json!({
        "apiVersion": "autoscaling/v2",
        "kind": "HorizontalPodAutoscaler",
        "metadata": { "name": "web-hpa", "namespace": "prod", "labels": { "app": "web" } },
        "spec": {
            "scaleTargetRef": { "apiVersion": "apps/v1", "kind": "Deployment", "name": "web" },
            "minReplicas": 2,
            "maxReplicas": 10,
            "metrics": [{
                "type": "Resource",
                "resource": {
                    "name": "cpu",
                    "target": { "type": "Utilization", "averageUtilization": 75 }
                }
            }]
        }
    });

    let mut session = EditSessionState::new(
        target("HorizontalPodAutoscaler", Some("prod"), "web-hpa"),
        1,
    );
    let yaml = format_raw_resource_yaml(&raw).expect("hpa yaml");
    assert!(session.apply_loaded(1, raw, yaml));
    assert!(matches!(
        session.form_model,
        Some(EditFormModel::HorizontalPodAutoscaler(_))
    ));

    let form = session.form_model.as_mut().expect("hpa form");
    let specs = collect_form_input_specs(form);
    assert!(
        specs
            .iter()
            .any(|(id, val, _)| id == "hpa:min_replicas" && val == "2")
    );
    assert!(
        specs
            .iter()
            .any(|(id, val, _)| id == "hpa:max_replicas" && val == "10")
    );
    assert!(
        specs
            .iter()
            .any(|(id, val, _)| id == "hpametric:0:target_value" && val == "75")
    );

    apply_input_value_to_form(form, "hpa:max_replicas", "20".to_string());
    apply_input_value_to_form(form, "hpa:target_name", "web-v2".to_string());
    apply_input_value_to_form(form, "hpametric:0:target_value", "85".to_string());
    apply_input_value_to_form(form, "kv:labels:0:value", "web-v2".to_string());

    match form {
        EditFormModel::HorizontalPodAutoscaler(v) => {
            assert_eq!(v.max_replicas, "20");
            assert_eq!(v.target_name, "web-v2");
            assert_eq!(v.metrics[0].target_value, "85");
            assert_eq!(v.labels[0].value, "web-v2");
        }
        other => panic!("expected HorizontalPodAutoscaler, got {other:?}"),
    }
}

#[test]
fn test_apply_input_value_updates_container_command_and_args_lists() {
    let deployment = json!({
        "apiVersion": "apps/v1",
        "kind": "Deployment",
        "metadata": { "name": "api", "namespace": "default" },
        "spec": {
            "replicas": 1,
            "selector": { "matchLabels": { "app": "api" } },
            "template": {
                "metadata": { "labels": { "app": "api" } },
                "spec": {
                    "containers": [{
                        "name": "app",
                        "image": "alpine:latest",
                        "command": ["/bin/sh"],
                        "args": ["-c", "echo hi"]
                    }]
                }
            }
        }
    });

    let mut form = orbit_core::kubernetes::edit_forms::extract_edit_form("Deployment", &deployment);
    apply_input_value_to_form(&mut form, "list:container:0:command:0", "/bin/bash".to_string());
    apply_input_value_to_form(&mut form, "list:container:0:args:1", "echo bye".to_string());

    let EditFormModel::Deployment(dep) = form else {
        panic!("expected Deployment form");
    };
    assert_eq!(dep.pod_spec.containers[0].command, vec!["/bin/bash"]);
    assert_eq!(dep.pod_spec.containers[0].args, vec!["-c", "echo bye"]);
}
