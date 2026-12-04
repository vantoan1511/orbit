use serde_json::json;

use crate::kubernetes::edit_forms::{
    EditFormModel, EditMode, IngressPathEntry, IngressRuleGroupEntry, IngressTlsEntry,
    KeyValueEntry, ServicePortEntry, apply_edit_form, extract_edit_form,
    format_editable_resource_yaml, transition_edit_mode, validate_edit_form,
};

#[test]
fn test_service_extract_apply_round_trip_preserves_untouched_fields() {
    let svc = json!({
        "apiVersion": "v1",
        "kind": "Service",
        "metadata": {
            "name": "web-svc",
            "namespace": "prod",
            "uid": "svc-uid-1",
            "resourceVersion": "55",
            "labels": { "app": "web" },
            "annotations": { "service.beta.kubernetes.io/aws-load-balancer-type": "nlb" }
        },
        "spec": {
            "type": "LoadBalancer",
            "clusterIP": "10.96.0.10",
            "externalTrafficPolicy": "Local",
            "loadBalancerIP": "203.0.113.10",
            "externalIPs": ["198.51.100.1", "198.51.100.2"],
            "sessionAffinity": "ClientIP",
            "sessionAffinityConfig": {
                "clientIP": { "timeoutSeconds": 3600 }
            },
            "ipFamilies": ["IPv4"],
            "selector": { "app": "web", "tier": "frontend" },
            "ports": [
                {
                    "name": "http",
                    "protocol": "TCP",
                    "port": 80,
                    "targetPort": 8080,
                    "nodePort": 30080,
                    "appProtocol": "http"
                },
                {
                    "name": "metrics",
                    "protocol": "TCP",
                    "port": 9090,
                    "targetPort": "metrics-port"
                }
            ]
        },
        "status": {
            "loadBalancer": {
                "ingress": [{ "ip": "203.0.113.10" }]
            }
        }
    });

    let mut form = extract_edit_form("Service", &svc);
    match &mut form {
        EditFormModel::Service(v) => {
            assert_eq!(v.service_type, "LoadBalancer");
            assert_eq!(v.cluster_ip, "10.96.0.10");
            assert_eq!(v.external_traffic_policy, "Local");
            assert_eq!(v.load_balancer_ip, "203.0.113.10");
            assert_eq!(v.external_ips, vec!["198.51.100.1", "198.51.100.2"]);
            assert_eq!(v.session_affinity, "ClientIP");
            assert_eq!(v.session_affinity_timeout, "3600");
            assert_eq!(v.selector.len(), 2);
            assert_eq!(v.ports.len(), 2);
            assert_eq!(v.ports[0].target_port, "8080");
            assert_eq!(v.ports[0].node_port, "30080");
            assert_eq!(v.ports[0].app_protocol, "http");
            assert_eq!(v.ports[1].target_port, "metrics-port");

            v.session_affinity_timeout = "7200".to_string();
            v.external_ips.push("198.51.100.3".to_string());
            v.ports[0].port = "8088".to_string();
            v.labels.push(KeyValueEntry {
                key: "env".to_string(),
                value: "prod".to_string(),
            });
        }
        other => panic!("expected Service, got {other:?}"),
    }

    assert!(validate_edit_form(&form).is_none());
    let updated = apply_edit_form(&svc, &form);

    assert_eq!(updated["metadata"]["uid"], "svc-uid-1");
    assert_eq!(updated["metadata"]["resourceVersion"], "55");
    assert_eq!(updated["metadata"]["labels"]["env"], "prod");
    assert_eq!(updated["spec"]["ipFamilies"][0], "IPv4");
    assert_eq!(
        updated["status"]["loadBalancer"]["ingress"][0]["ip"],
        "203.0.113.10"
    );
    assert_eq!(
        updated["spec"]["sessionAffinityConfig"]["clientIP"]["timeoutSeconds"],
        7200
    );
    assert_eq!(updated["spec"]["externalIPs"][2], "198.51.100.3");
    assert_eq!(updated["spec"]["ports"][0]["port"], 8088);
    assert_eq!(updated["spec"]["ports"][0]["targetPort"], 8080);
    assert_eq!(updated["spec"]["ports"][1]["targetPort"], "metrics-port");
}

#[test]
fn test_service_external_name_clears_cluster_fields_and_validates_host() {
    let svc = json!({
        "apiVersion": "v1",
        "kind": "Service",
        "metadata": { "name": "ext-db", "namespace": "default" },
        "spec": {
            "type": "LoadBalancer",
            "clusterIP": "10.96.0.20",
            "clusterIPs": ["10.96.0.20"],
            "loadBalancerIP": "203.0.113.20",
            "externalTrafficPolicy": "Local",
            "selector": { "app": "db" }
        }
    });

    let mut form = extract_edit_form("Service", &svc);
    if let EditFormModel::Service(ref mut v) = form {
        v.service_type = "ExternalName".to_string();
        v.external_name = "bad host!".to_string();
    }
    assert!(validate_edit_form(&form).is_some());

    if let EditFormModel::Service(ref mut v) = form {
        v.external_name = "db.example.com".to_string();
    }
    assert!(validate_edit_form(&form).is_none());

    let updated = apply_edit_form(&svc, &form);
    assert_eq!(updated["spec"]["type"], "ExternalName");
    assert_eq!(updated["spec"]["externalName"], "db.example.com");
    assert!(updated["spec"].get("clusterIP").is_none());
    assert!(updated["spec"].get("clusterIPs").is_none());
    assert!(updated["spec"].get("loadBalancerIP").is_none());
    assert!(updated["spec"].get("externalTrafficPolicy").is_none());
    assert!(updated["spec"].get("selector").is_none());
}

#[test]
fn test_service_validation_rejects_duplicate_ports_missing_multi_port_names_bad_nodeport_and_bad_ip()
 {
    let svc = json!({
        "apiVersion": "v1",
        "kind": "Service",
        "metadata": { "name": "api", "namespace": "default" },
        "spec": {
            "type": "NodePort",
            "ports": [{ "name": "http", "protocol": "TCP", "port": 80, "targetPort": 8080, "nodePort": 30080 }]
        }
    });

    // Duplicate (port, protocol)
    let mut dup_port = extract_edit_form("Service", &svc);
    if let EditFormModel::Service(ref mut v) = dup_port {
        v.ports.push(ServicePortEntry {
            name: "http-alt".to_string(),
            protocol: "TCP".to_string(),
            port: "80".to_string(),
            target_port: "8081".to_string(),
            node_port: String::new(),
            app_protocol: String::new(),
        });
    }
    assert!(validate_edit_form(&dup_port).is_some());

    // Missing name when multiple ports exist
    let mut missing_name = extract_edit_form("Service", &svc);
    if let EditFormModel::Service(ref mut v) = missing_name {
        v.ports.push(ServicePortEntry {
            name: String::new(),
            protocol: "TCP".to_string(),
            port: "443".to_string(),
            target_port: "8443".to_string(),
            node_port: String::new(),
            app_protocol: String::new(),
        });
    }
    assert!(validate_edit_form(&missing_name).is_some());

    // Duplicate nodePort
    let mut dup_nodeport = extract_edit_form("Service", &svc);
    if let EditFormModel::Service(ref mut v) = dup_nodeport {
        v.ports.push(ServicePortEntry {
            name: "https".to_string(),
            protocol: "TCP".to_string(),
            port: "443".to_string(),
            target_port: "8443".to_string(),
            node_port: "30080".to_string(),
            app_protocol: String::new(),
        });
    }
    assert!(validate_edit_form(&dup_nodeport).is_some());

    // Invalid externalIP
    let mut bad_ip = extract_edit_form("Service", &svc);
    if let EditFormModel::Service(ref mut v) = bad_ip {
        v.external_ips.push("not-an-ip".to_string());
    }
    assert!(validate_edit_form(&bad_ip).is_some());

    // Invalid session affinity timeout
    let mut bad_timeout = extract_edit_form("Service", &svc);
    if let EditFormModel::Service(ref mut v) = bad_timeout {
        v.session_affinity = "ClientIP".to_string();
        v.session_affinity_timeout = "99999".to_string();
    }
    assert!(validate_edit_form(&bad_timeout).is_some());
}

#[test]
fn test_ingress_extract_apply_round_trip_preserves_untouched_fields() {
    let ing = json!({
        "apiVersion": "networking.k8s.io/v1",
        "kind": "Ingress",
        "metadata": {
            "name": "web-ing",
            "namespace": "prod",
            "uid": "ing-uid-1",
            "resourceVersion": "77",
            "labels": { "app": "web" },
            "annotations": { "nginx.ingress.kubernetes.io/rewrite-target": "/" }
        },
        "spec": {
            "ingressClassName": "nginx",
            "defaultBackend": {
                "service": {
                    "name": "fallback-svc",
                    "port": { "number": 8080 }
                }
            },
            "rules": [
                {
                    "host": "app.example.com",
                    "http": {
                        "paths": [
                            {
                                "path": "/api",
                                "pathType": "Prefix",
                                "backend": {
                                    "service": { "name": "api-svc", "port": { "name": "http" } }
                                }
                            },
                            {
                                "path": "/health",
                                "pathType": "Exact",
                                "backend": {
                                    "service": { "name": "health-svc", "port": { "number": 8081 } }
                                }
                            }
                        ]
                    }
                }
            ],
            "tls": [
                {
                    "secretName": "web-tls",
                    "hosts": ["app.example.com", "*.example.com"]
                }
            ]
        },
        "status": {
            "loadBalancer": {
                "ingress": [{ "hostname": "lb.example.com" }]
            }
        }
    });

    let mut form = extract_edit_form("Ingress", &ing);
    match &mut form {
        EditFormModel::Ingress(v) => {
            assert_eq!(v.ingress_class_name, "nginx");
            assert_eq!(v.default_backend_service_name, "fallback-svc");
            assert_eq!(v.default_backend_service_port, "8080");
            assert_eq!(v.rules.len(), 1);
            assert_eq!(v.rules[0].host, "app.example.com");
            assert_eq!(v.rules[0].paths.len(), 2);
            assert_eq!(v.rules[0].paths[0].service_port, "http");
            assert_eq!(v.rules[0].paths[1].service_port, "8081");
            assert_eq!(v.tls.len(), 1);
            assert_eq!(v.tls[0].secret_name, "web-tls");
            assert_eq!(v.tls[0].hosts, "app.example.com, *.example.com");

            v.ingress_class_name = "traefik".to_string();
            v.rules.push(IngressRuleGroupEntry {
                host: "*.example.com".to_string(),
                paths: vec![IngressPathEntry {
                    path: "/".to_string(),
                    path_type: "Prefix".to_string(),
                    service_name: "wildcard-svc".to_string(),
                    service_port: "80".to_string(),
                }],
            });
            v.tls.push(IngressTlsEntry {
                secret_name: "extra-tls".to_string(),
                hosts: "extra.example.com".to_string(),
            });
        }
        other => panic!("expected Ingress, got {other:?}"),
    }

    assert!(validate_edit_form(&form).is_none());
    let updated = apply_edit_form(&ing, &form);

    assert_eq!(updated["metadata"]["uid"], "ing-uid-1");
    assert_eq!(updated["metadata"]["resourceVersion"], "77");
    assert_eq!(
        updated["status"]["loadBalancer"]["ingress"][0]["hostname"],
        "lb.example.com"
    );
    assert_eq!(updated["spec"]["ingressClassName"], "traefik");
    assert_eq!(
        updated["spec"]["defaultBackend"]["service"]["port"]["number"],
        8080
    );
    assert_eq!(
        updated["spec"]["rules"][0]["http"]["paths"][0]["backend"]["service"]["port"]["name"],
        "http"
    );
    assert_eq!(updated["spec"]["rules"][1]["host"], "*.example.com");
    assert_eq!(
        updated["spec"]["rules"][1]["http"]["paths"][0]["backend"]["service"]["port"]["number"],
        80
    );
    assert_eq!(updated["spec"]["tls"][1]["secretName"], "extra-tls");
}

#[test]
fn test_ingress_validation_rejects_duplicate_hosts_invalid_paths_bad_service_names_and_ports() {
    let ing = json!({
        "apiVersion": "networking.k8s.io/v1",
        "kind": "Ingress",
        "metadata": { "name": "web-ing", "namespace": "default" },
        "spec": {
            "rules": [{
                "host": "app.example.com",
                "http": {
                    "paths": [{
                        "path": "/",
                        "pathType": "Prefix",
                        "backend": { "service": { "name": "web", "port": { "number": 80 } } }
                    }]
                }
            }]
        }
    });

    // Duplicate host
    let mut dup_host = extract_edit_form("Ingress", &ing);
    if let EditFormModel::Ingress(ref mut v) = dup_host {
        v.rules.push(IngressRuleGroupEntry {
            host: "app.example.com".to_string(),
            paths: vec![IngressPathEntry {
                path: "/v2".to_string(),
                path_type: "Prefix".to_string(),
                service_name: "web-v2".to_string(),
                service_port: "80".to_string(),
            }],
        });
    }
    assert!(validate_edit_form(&dup_host).is_some());

    // Invalid path (must start with '/')
    let mut bad_path = extract_edit_form("Ingress", &ing);
    if let EditFormModel::Ingress(ref mut v) = bad_path {
        v.rules[0].paths[0].path = "no-leading-slash".to_string();
    }
    assert!(validate_edit_form(&bad_path).is_some());

    // Invalid service name
    let mut bad_svc = extract_edit_form("Ingress", &ing);
    if let EditFormModel::Ingress(ref mut v) = bad_svc {
        v.rules[0].paths[0].service_name = "INVALID_SVC".to_string();
    }
    assert!(validate_edit_form(&bad_svc).is_some());

    // Invalid service port
    let mut bad_port = extract_edit_form("Ingress", &ing);
    if let EditFormModel::Ingress(ref mut v) = bad_port {
        v.rules[0].paths[0].service_port = "70000".to_string();
    }
    assert!(validate_edit_form(&bad_port).is_some());

    // Dotted RFC 1123 IngressClass name is valid
    let mut dotted_class = extract_edit_form("Ingress", &ing);
    if let EditFormModel::Ingress(ref mut v) = dotted_class {
        v.ingress_class_name = "alb.ingress.kubernetes.io".to_string();
    }
    assert!(validate_edit_form(&dotted_class).is_none());

    // Default backend service requires a port
    let mut missing_default_port = extract_edit_form("Ingress", &ing);
    if let EditFormModel::Ingress(ref mut v) = missing_default_port {
        v.default_backend_service_name = "fallback-svc".to_string();
        v.default_backend_service_port = String::new();
    }
    assert!(validate_edit_form(&missing_default_port).is_some());
}

#[test]
fn test_service_and_ingress_bidirectional_yaml_mode_transition() {
    let svc = json!({
        "apiVersion": "v1",
        "kind": "Service",
        "metadata": { "name": "web", "namespace": "default" },
        "spec": {
            "type": "ClusterIP",
            "ports": [{ "name": "http", "port": 80, "targetPort": 8080, "protocol": "TCP" }]
        }
    });
    let svc_yaml = format_editable_resource_yaml(&svc).expect("svc yaml");
    let edited_svc_yaml = svc_yaml.replace("port: 80", "port: 8080");
    let svc_transition =
        transition_edit_mode(EditMode::Form, "Service", &svc, &edited_svc_yaml).expect("svc form");
    match svc_transition.form_model {
        Some(EditFormModel::Service(v)) => assert_eq!(v.ports[0].port, "8080"),
        other => panic!("expected Service form, got {other:?}"),
    }

    let ing = json!({
        "apiVersion": "networking.k8s.io/v1",
        "kind": "Ingress",
        "metadata": { "name": "web", "namespace": "default" },
        "spec": { "ingressClassName": "nginx" }
    });
    let ing_yaml = format_editable_resource_yaml(&ing).expect("ing yaml");
    let edited_ing_yaml = ing_yaml.replace("nginx", "haproxy");
    let ing_transition =
        transition_edit_mode(EditMode::Form, "Ingress", &ing, &edited_ing_yaml).expect("ing form");
    match ing_transition.form_model {
        Some(EditFormModel::Ingress(v)) => assert_eq!(v.ingress_class_name, "haproxy"),
        other => panic!("expected Ingress form, got {other:?}"),
    }
}
