use std::collections::HashMap;
use std::time::Duration;

use k8s_openapi::api::core::v1::{Endpoints, Service};
use kube::{
    api::{Api, ListParams},
    Client,
};

use crate::kubernetes::{models, namespaces::format_age};

pub const SERVICE_FETCH_TIMEOUT: Duration = Duration::from_secs(10);

pub fn format_service_port_target(port: &k8s_openapi::api::core::v1::ServicePort) -> String {
    port.target_port
        .as_ref()
        .map(|tp| match tp {
            k8s_openapi::apimachinery::pkg::util::intstr::IntOrString::Int(i) => i.to_string(),
            k8s_openapi::apimachinery::pkg::util::intstr::IntOrString::String(s) => s.clone(),
        })
        .unwrap_or_else(|| "-".to_string())
}

pub fn map_service(s: &Service) -> models::ServiceInfo {
    let name = s.metadata.name.clone().unwrap_or_default();
    let namespace_name = s.metadata.namespace.clone().unwrap_or_default();
    let uid = s.metadata.uid.clone().unwrap_or_default();

    let age = format_age(&s.metadata.creation_timestamp);
    let created = s
        .metadata
        .creation_timestamp
        .as_ref()
        .map(|t| t.0.format("%b %d, %Y, %I:%M %p").to_string())
        .unwrap_or_default();

    let spec = s.spec.as_ref();

    let service_type = spec
        .and_then(|sp| sp.type_.clone())
        .unwrap_or_else(|| "ClusterIP".to_string());
    let cluster_ip = spec
        .and_then(|sp| sp.cluster_ip.clone())
        .unwrap_or_else(|| "-".to_string());

    let session_affinity = spec
        .and_then(|sp| sp.session_affinity.clone())
        .unwrap_or_else(|| "None".to_string());
    let internal_traffic_policy = spec.and_then(|sp| sp.internal_traffic_policy.clone());

    let mut external_ip = "-".to_string();
    if let Some(sp) = spec {
        if let Some(ext_ips) = &sp.external_ips {
            if !ext_ips.is_empty() {
                external_ip = ext_ips.join(", ");
            }
        } else if service_type == "ExternalName" {
            if let Some(ext_name) = &sp.external_name {
                external_ip = ext_name.clone();
            }
        } else if service_type == "LoadBalancer" {
            let ips: Vec<String> = s
                .status
                .as_ref()
                .and_then(|status| status.load_balancer.as_ref())
                .and_then(|lb| lb.ingress.as_ref())
                .map(|ingress| {
                    ingress
                        .iter()
                        .filter_map(|ing| ing.ip.clone().or_else(|| ing.hostname.clone()))
                        .collect()
                })
                .unwrap_or_default();

            if !ips.is_empty() {
                external_ip = ips.join(", ");
            } else {
                external_ip = "<pending>".to_string();
            }
        }
    }

    let mut ports_str = Vec::new();
    let ports_list = spec
        .and_then(|sp| sp.ports.as_ref())
        .cloned()
        .unwrap_or_default();

    for p in &ports_list {
        let port_val = p.port;
        let protocol = p.protocol.as_deref().unwrap_or("TCP");
        let node_port = p.node_port;

        let mut p_str = format!("{}/{}", port_val, protocol);
        if let Some(np) = node_port {
            p_str = format!("{}:{}/{}", port_val, np, protocol);
        }
        ports_str.push(p_str);
    }
    let ports = if ports_str.is_empty() {
        "-".to_string()
    } else {
        ports_str.join("\n")
    };

    let endpoints = "-".to_string();
    let endpoints_list = Vec::new();

    let selector = spec.and_then(|sp| sp.selector.clone()).unwrap_or_default();
    let labels = s.metadata.labels.clone().unwrap_or_default();
    let events = Vec::new();

    models::ServiceInfo {
        name,
        namespace: namespace_name,
        r#type: service_type,
        cluster_ip,
        external_ip,
        ports,
        endpoints,
        age,
        session_affinity,
        internal_traffic_policy,
        created,
        uid,
        selector,
        labels,
        ports_list,
        endpoints_list,
        events,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ServiceEndpointsSnapshot {
    pub endpoints: String,
    pub endpoints_list: Vec<String>,
}

/// Extracts ready `"ip:port"` addresses and a compact summary string (e.g. `"2 ready"` or `"-"`)
/// from a Kubernetes `Endpoints` object.
pub fn extract_endpoints_summary(endpoints: &Endpoints) -> ServiceEndpointsSnapshot {
    let mut formatted = Vec::new();
    if let Some(subsets) = &endpoints.subsets {
        for subset in subsets {
            let Some(addresses) = &subset.addresses else {
                continue;
            };
            let ports = subset.ports.as_deref().unwrap_or(&[]);
            if ports.is_empty() {
                for addr in addresses {
                    formatted.push(addr.ip.clone());
                }
            } else {
                for addr in addresses {
                    for port in ports {
                        formatted.push(format!("{}:{}", addr.ip, port.port));
                    }
                }
            }
        }
    }

    let summary = if formatted.is_empty() {
        "-".to_string()
    } else {
        format!("{} ready", formatted.len())
    };
    ServiceEndpointsSnapshot {
        endpoints: summary,
        endpoints_list: formatted,
    }
}

/// Formats ready addresses from a Kubernetes `Endpoints` object into `"ip:port"` strings
/// and a compact summary string (e.g. `"2 ready"` or `"-"` when empty).
pub fn apply_endpoints_to_service(service: &mut models::ServiceInfo, endpoints: &Endpoints) {
    let snapshot = extract_endpoints_summary(endpoints);
    service.endpoints = snapshot.endpoints;
    service.endpoints_list = snapshot.endpoints_list;
}

/// Maps Kubernetes `Service` objects and attaches ready `Endpoints` snapshots in O(S + E)
/// using borrowed `(namespace, name)` keys.
pub fn aggregate_services_with_endpoints(
    services: &[Service],
    endpoints: Option<&[Endpoints]>,
) -> Vec<models::ServiceInfo> {
    let ep_map: HashMap<(&str, &str), &Endpoints> = endpoints
        .unwrap_or(&[])
        .iter()
        .filter_map(|ep| {
            let name = ep.metadata.name.as_deref()?;
            let ns = ep.metadata.namespace.as_deref().unwrap_or_default();
            Some(((ns, name), ep))
        })
        .collect();

    services
        .iter()
        .map(|s| {
            let mut info = map_service(s);
            if let Some(ep) = ep_map
                .get(&(info.namespace.as_str(), info.name.as_str()))
                .copied()
            {
                apply_endpoints_to_service(&mut info, ep);
            }
            info
        })
        .collect()
}

pub async fn list_services(
    client: &Client,
    namespace: Option<String>,
) -> Result<Vec<models::ServiceInfo>, kube::Error> {
    let api: Api<Service> = if let Some(ref ns) = namespace {
        Api::namespaced(client.clone(), ns)
    } else {
        Api::all(client.clone())
    };
    let ep_api: Api<Endpoints> = if let Some(ref ns) = namespace {
        Api::namespaced(client.clone(), ns)
    } else {
        Api::all(client.clone())
    };

    let lp = ListParams::default();
    let (svc_res, ep_res) = tokio::join!(api.list(&lp), ep_api.list(&lp));

    let services = svc_res?;
    let endpoints = match ep_res {
        Ok(ep_list) => Some(ep_list.items),
        Err(e) => {
            tracing::warn!(error = %e, "Could not list endpoints for services");
            None
        }
    };

    Ok(aggregate_services_with_endpoints(
        &services.items,
        endpoints.as_deref(),
    ))
}

pub async fn fetch_services(
    client: &Client,
    namespace: Option<String>,
) -> Result<Vec<models::ServiceInfo>, String> {
    match tokio::time::timeout(SERVICE_FETCH_TIMEOUT, list_services(client, namespace)).await {
        Ok(Ok(list)) => Ok(list),
        Ok(Err(kube::Error::Api(api_err))) => Err(api_err.message),
        Ok(Err(err)) => Err(err.to_string()),
        Err(_) => Err("Timed out fetching services after 10s".to_string()),
    }
}

#[cfg(test)]
#[path = "../tests/services.rs"]
mod tests;
