use super::*;
use k8s_openapi::api::core::v1::{
    EndpointAddress, EndpointPort, EndpointSubset, LoadBalancerIngress, LoadBalancerStatus,
    ServicePort, ServiceSpec, ServiceStatus,
};
use k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta;
use std::collections::BTreeMap;

#[test]
fn test_map_service_handles_clusterip_nodeport_loadbalancer_externalname() {
    let mut selector = BTreeMap::new();
    selector.insert("app".to_string(), "api".to_string());
    let mut labels = BTreeMap::new();
    labels.insert("tier".to_string(), "backend".to_string());

    let cluster_ip_svc = Service {
        metadata: ObjectMeta {
            name: Some("api-svc".to_string()),
            namespace: Some("prod".to_string()),
            uid: Some("uid-1".to_string()),
            labels: Some(labels.clone()),
            ..Default::default()
        },
        spec: Some(ServiceSpec {
            type_: Some("ClusterIP".to_string()),
            cluster_ip: Some("10.96.0.10".to_string()),
            selector: Some(selector.clone()),
            ports: Some(vec![ServicePort {
                port: 80,
                protocol: Some("TCP".to_string()),
                ..Default::default()
            }]),
            ..Default::default()
        }),
        ..Default::default()
    };

    let mapped = map_service(&cluster_ip_svc);
    assert_eq!(mapped.name, "api-svc");
    assert_eq!(mapped.namespace, "prod");
    assert_eq!(mapped.r#type, "ClusterIP");
    assert_eq!(mapped.cluster_ip, "10.96.0.10");
    assert_eq!(mapped.external_ip, "-");
    assert_eq!(mapped.ports, "80/TCP");
    assert_eq!(mapped.endpoints, "-");
    assert_eq!(mapped.selector, selector);
    assert_eq!(mapped.labels, labels);
    assert_eq!(mapped.ports_list.len(), 1);

    let nodeport_svc = Service {
        metadata: ObjectMeta {
            name: Some("np-svc".to_string()),
            namespace: Some("default".to_string()),
            ..Default::default()
        },
        spec: Some(ServiceSpec {
            type_: Some("NodePort".to_string()),
            cluster_ip: Some("10.96.0.20".to_string()),
            ports: Some(vec![ServicePort {
                port: 443,
                node_port: Some(30443),
                protocol: Some("TCP".to_string()),
                ..Default::default()
            }]),
            ..Default::default()
        }),
        ..Default::default()
    };
    let np_mapped = map_service(&nodeport_svc);
    assert_eq!(np_mapped.r#type, "NodePort");
    assert_eq!(np_mapped.ports, "443:30443/TCP");

    let lb_ready_svc = Service {
        metadata: ObjectMeta {
            name: Some("lb-ready".to_string()),
            namespace: Some("default".to_string()),
            ..Default::default()
        },
        spec: Some(ServiceSpec {
            type_: Some("LoadBalancer".to_string()),
            cluster_ip: Some("10.96.0.30".to_string()),
            ..Default::default()
        }),
        status: Some(ServiceStatus {
            load_balancer: Some(LoadBalancerStatus {
                ingress: Some(vec![LoadBalancerIngress {
                    ip: Some("34.120.0.1".to_string()),
                    ..Default::default()
                }]),
            }),
            ..Default::default()
        }),
    };
    assert_eq!(map_service(&lb_ready_svc).external_ip, "34.120.0.1");

    let lb_pending_svc = Service {
        metadata: ObjectMeta {
            name: Some("lb-pending".to_string()),
            namespace: Some("default".to_string()),
            ..Default::default()
        },
        spec: Some(ServiceSpec {
            type_: Some("LoadBalancer".to_string()),
            cluster_ip: Some("10.96.0.31".to_string()),
            ..Default::default()
        }),
        ..Default::default()
    };
    assert_eq!(map_service(&lb_pending_svc).external_ip, "<pending>");

    let ext_name_svc = Service {
        metadata: ObjectMeta {
            name: Some("ext-svc".to_string()),
            namespace: Some("default".to_string()),
            ..Default::default()
        },
        spec: Some(ServiceSpec {
            type_: Some("ExternalName".to_string()),
            external_name: Some("db.example.com".to_string()),
            ..Default::default()
        }),
        ..Default::default()
    };
    let ext_mapped = map_service(&ext_name_svc);
    assert_eq!(ext_mapped.r#type, "ExternalName");
    assert_eq!(ext_mapped.external_ip, "db.example.com");
}

#[test]
fn test_apply_endpoints_to_service_formats_ready_addresses_and_summary() {
    let mut svc = map_service(&Service {
        metadata: ObjectMeta {
            name: Some("api-svc".to_string()),
            namespace: Some("prod".to_string()),
            ..Default::default()
        },
        ..Default::default()
    });

    let endpoints = Endpoints {
        metadata: ObjectMeta {
            name: Some("api-svc".to_string()),
            namespace: Some("prod".to_string()),
            ..Default::default()
        },
        subsets: Some(vec![EndpointSubset {
            addresses: Some(vec![
                EndpointAddress {
                    ip: "10.244.0.5".to_string(),
                    ..Default::default()
                },
                EndpointAddress {
                    ip: "10.244.0.6".to_string(),
                    ..Default::default()
                },
            ]),
            ports: Some(vec![EndpointPort {
                port: 8080,
                ..Default::default()
            }]),
            ..Default::default()
        }]),
    };

    apply_endpoints_to_service(&mut svc, &endpoints);
    assert_eq!(
        svc.endpoints_list,
        vec!["10.244.0.5:8080".to_string(), "10.244.0.6:8080".to_string()]
    );
    assert_eq!(svc.endpoints, "2 ready");

    let empty_endpoints = Endpoints::default();
    apply_endpoints_to_service(&mut svc, &empty_endpoints);
    assert!(svc.endpoints_list.is_empty());
    assert_eq!(svc.endpoints, "-");
}

#[test]
fn extract_endpoints_summary_formats_ready_count_and_addresses() {
    let empty = extract_endpoints_summary(&Endpoints::default());
    assert_eq!(empty.endpoints, "-");
    assert!(empty.endpoints_list.is_empty());

    let endpoints = Endpoints {
        subsets: Some(vec![EndpointSubset {
            addresses: Some(vec![
                EndpointAddress {
                    ip: "10.0.0.1".to_string(),
                    ..Default::default()
                },
                EndpointAddress {
                    ip: "10.0.0.2".to_string(),
                    ..Default::default()
                },
            ]),
            ports: Some(vec![EndpointPort {
                port: 80,
                ..Default::default()
            }]),
            ..Default::default()
        }]),
        ..Default::default()
    };
    let snapshot = extract_endpoints_summary(&endpoints);
    assert_eq!(snapshot.endpoints, "2 ready");
    assert_eq!(
        snapshot.endpoints_list,
        vec!["10.0.0.1:80".to_string(), "10.0.0.2:80".to_string()]
    );
}

#[test]
fn test_aggregate_services_with_endpoints_matches_namespace_and_name_across_120_services() {
    let namespaces = ["ns-a", "ns-b", "ns-c"];
    let mut services = Vec::with_capacity(120);
    let mut endpoints = Vec::with_capacity(120);

    for i in 0..120 {
        let ns = namespaces[i % namespaces.len()];
        // Reuse service names across namespaces to ensure namespace-qualified lookup
        let name = format!("svc-{}", i / namespaces.len());
        services.push(Service {
            metadata: ObjectMeta {
                name: Some(name.clone()),
                namespace: Some(ns.to_string()),
                ..Default::default()
            },
            ..Default::default()
        });
        endpoints.push(Endpoints {
            metadata: ObjectMeta {
                name: Some(name),
                namespace: Some(ns.to_string()),
                ..Default::default()
            },
            subsets: Some(vec![EndpointSubset {
                addresses: Some(vec![EndpointAddress {
                    ip: format!(
                        "10.0.{}.{}",
                        i % namespaces.len(),
                        (i / namespaces.len()) + 1
                    ),
                    ..Default::default()
                }]),
                ports: Some(vec![EndpointPort {
                    port: 8080,
                    ..Default::default()
                }]),
                ..Default::default()
            }]),
        });
    }

    let aggregated = aggregate_services_with_endpoints(&services, Some(&endpoints));
    assert_eq!(aggregated.len(), 120);
    for (i, svc) in aggregated.iter().enumerate() {
        let expected_ip = format!(
            "10.0.{}.{}:8080",
            i % namespaces.len(),
            (i / namespaces.len()) + 1
        );
        assert_eq!(svc.endpoints, "1 ready");
        assert_eq!(svc.endpoints_list, vec![expected_ip]);
    }

    // Graceful degradation when endpoints list is None
    let degraded = aggregate_services_with_endpoints(&services[..3], None);
    assert_eq!(degraded.len(), 3);
    for svc in degraded {
        assert_eq!(svc.endpoints, "-");
        assert!(svc.endpoints_list.is_empty());
    }
}

#[test]
fn test_map_service_empty_external_ips_falls_through_to_lb_and_external_name() {
    let lb_svc = Service {
        metadata: ObjectMeta {
            name: Some("lb-empty-ext".to_string()),
            namespace: Some("default".to_string()),
            ..Default::default()
        },
        spec: Some(ServiceSpec {
            type_: Some("LoadBalancer".to_string()),
            external_ips: Some(Vec::new()),
            ..Default::default()
        }),
        status: Some(ServiceStatus {
            load_balancer: Some(LoadBalancerStatus {
                ingress: Some(vec![LoadBalancerIngress {
                    ip: Some("203.0.113.10".to_string()),
                    ..Default::default()
                }]),
            }),
            ..Default::default()
        }),
    };
    assert_eq!(map_service(&lb_svc).external_ip, "203.0.113.10");

    let ext_svc = Service {
        metadata: ObjectMeta {
            name: Some("ext-empty-ips".to_string()),
            namespace: Some("default".to_string()),
            ..Default::default()
        },
        spec: Some(ServiceSpec {
            type_: Some("ExternalName".to_string()),
            external_ips: Some(Vec::new()),
            external_name: Some("db.example.com".to_string()),
            ..Default::default()
        }),
        ..Default::default()
    };
    assert_eq!(map_service(&ext_svc).external_ip, "db.example.com");
}
