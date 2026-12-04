use std::collections::HashSet;
use std::net::IpAddr;

use serde_json::{Map, Value};

use super::{
    KeyValueEntry, apply_meta_labels_annotations, clean_string_vec, ensure_object_mut,
    int_or_empty_str, is_valid_host, is_valid_k8s_label, is_valid_k8s_name, is_valid_port,
    kv_entries_to_map, map_to_kv_entries, non_empty_str, set_or_remove_map_field,
    set_or_remove_trimmed_str, str_or_default, value_as_string, value_to_string_vec,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServicePortEntry {
    pub name: String,
    pub protocol: String,
    pub port: String,
    pub target_port: String,
    pub node_port: String,
    pub app_protocol: String,
}

impl Default for ServicePortEntry {
    fn default() -> Self {
        Self {
            name: String::new(),
            protocol: "TCP".to_string(),
            port: String::new(),
            target_port: String::new(),
            node_port: String::new(),
            app_protocol: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceFormValues {
    pub service_type: String,
    pub cluster_ip: String,
    pub external_name: String,
    pub external_traffic_policy: String,
    pub load_balancer_ip: String,
    pub external_ips: Vec<String>,
    pub session_affinity: String,
    pub session_affinity_timeout: String,
    pub selector: Vec<KeyValueEntry>,
    pub ports: Vec<ServicePortEntry>,
    pub labels: Vec<KeyValueEntry>,
    pub annotations: Vec<KeyValueEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IngressPathEntry {
    pub path: String,
    pub path_type: String,
    pub service_name: String,
    pub service_port: String,
}

impl Default for IngressPathEntry {
    fn default() -> Self {
        Self {
            path: "/".to_string(),
            path_type: "Prefix".to_string(),
            service_name: String::new(),
            service_port: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct IngressRuleGroupEntry {
    pub host: String,
    pub paths: Vec<IngressPathEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct IngressTlsEntry {
    pub secret_name: String,
    pub hosts: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IngressFormValues {
    pub ingress_class_name: String,
    pub default_backend_service_name: String,
    pub default_backend_service_port: String,
    pub rules: Vec<IngressRuleGroupEntry>,
    pub tls: Vec<IngressTlsEntry>,
    pub labels: Vec<KeyValueEntry>,
    pub annotations: Vec<KeyValueEntry>,
}

fn is_valid_service_port_ref(port: &str) -> bool {
    let trimmed = port.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.bytes().all(|b| b.is_ascii_digit()) {
        is_valid_port(trimmed)
    } else {
        is_valid_k8s_label(trimmed)
    }
}

fn extract_service_backend(backend: Option<&Map<String, Value>>) -> (String, String) {
    let svc = backend
        .and_then(|b| b.get("service"))
        .and_then(Value::as_object);
    let name = non_empty_str(svc, "name");
    let port_obj = svc.and_then(|s| s.get("port")).and_then(Value::as_object);
    let port = port_obj
        .and_then(|p| {
            p.get("number")
                .map(value_as_string)
                .filter(|s| !s.is_empty())
                .or_else(|| p.get("name").and_then(Value::as_str).map(ToOwned::to_owned))
        })
        .unwrap_or_default();
    (name, port)
}

fn build_service_backend(service_name: &str, service_port: &str) -> Value {
    let mut svc = Map::new();
    svc.insert(
        "name".to_string(),
        Value::String(service_name.trim().to_string()),
    );
    let trimmed_port = service_port.trim();
    if !trimmed_port.is_empty() {
        let mut port_obj = Map::new();
        if trimmed_port.bytes().all(|b| b.is_ascii_digit()) {
            if let Ok(num) = trimmed_port.parse::<u16>() {
                port_obj.insert("number".to_string(), Value::Number(num.into()));
            }
        } else {
            port_obj.insert("name".to_string(), Value::String(trimmed_port.to_string()));
        }
        if !port_obj.is_empty() {
            svc.insert("port".to_string(), Value::Object(port_obj));
        }
    }
    let mut backend = Map::new();
    backend.insert("service".to_string(), Value::Object(svc));
    Value::Object(backend)
}

pub(super) fn extract_service_form(
    meta: Option<&Map<String, Value>>,
    spec: Option<&Map<String, Value>>,
) -> ServiceFormValues {
    let timeout = spec
        .and_then(|s| s.get("sessionAffinityConfig"))
        .and_then(Value::as_object)
        .and_then(|cfg| cfg.get("clientIP"))
        .and_then(Value::as_object);

    let ports = spec
        .and_then(|s| s.get("ports"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_object)
                .map(|p| ServicePortEntry {
                    name: non_empty_str(Some(p), "name"),
                    protocol: str_or_default(Some(p), "protocol", "TCP"),
                    port: int_or_empty_str(Some(p), "port"),
                    target_port: p.get("targetPort").map(value_as_string).unwrap_or_default(),
                    node_port: int_or_empty_str(Some(p), "nodePort"),
                    app_protocol: non_empty_str(Some(p), "appProtocol"),
                })
                .collect()
        })
        .unwrap_or_default();

    ServiceFormValues {
        service_type: str_or_default(spec, "type", "ClusterIP"),
        cluster_ip: non_empty_str(spec, "clusterIP"),
        external_name: non_empty_str(spec, "externalName"),
        external_traffic_policy: str_or_default(spec, "externalTrafficPolicy", "Cluster"),
        load_balancer_ip: non_empty_str(spec, "loadBalancerIP"),
        external_ips: value_to_string_vec(spec.and_then(|s| s.get("externalIPs"))),
        session_affinity: str_or_default(spec, "sessionAffinity", "None"),
        session_affinity_timeout: int_or_empty_str(timeout, "timeoutSeconds"),
        selector: map_to_kv_entries(spec.and_then(|s| s.get("selector"))),
        ports,
        labels: map_to_kv_entries(meta.and_then(|m| m.get("labels"))),
        annotations: map_to_kv_entries(meta.and_then(|m| m.get("annotations"))),
    }
}

pub(super) fn apply_service_form(root: &mut Map<String, Value>, svc: &ServiceFormValues) {
    apply_meta_labels_annotations(root, &svc.labels, &svc.annotations);
    let spec = ensure_object_mut(root, "spec");

    let svc_type = if svc.service_type.trim().is_empty() {
        "ClusterIP"
    } else {
        svc.service_type.trim()
    };
    spec.insert("type".to_string(), Value::String(svc_type.to_string()));

    let supports_node_port = matches!(svc_type, "NodePort" | "LoadBalancer");

    if svc_type == "ExternalName" {
        set_or_remove_trimmed_str(spec, "externalName", &svc.external_name);
        spec.remove("clusterIP");
        spec.remove("clusterIPs");
        spec.remove("loadBalancerIP");
        spec.remove("externalTrafficPolicy");
        spec.remove("selector");
    } else {
        spec.remove("externalName");
        set_or_remove_trimmed_str(spec, "clusterIP", &svc.cluster_ip);
        set_or_remove_map_field(spec, "selector", kv_entries_to_map(&svc.selector));

        if supports_node_port {
            set_or_remove_trimmed_str(spec, "externalTrafficPolicy", &svc.external_traffic_policy);
        } else {
            spec.remove("externalTrafficPolicy");
        }

        if svc_type == "LoadBalancer" {
            set_or_remove_trimmed_str(spec, "loadBalancerIP", &svc.load_balancer_ip);
        } else {
            spec.remove("loadBalancerIP");
        }
    }

    let clean_ips = clean_string_vec(&svc.external_ips);
    if clean_ips.is_empty() {
        spec.remove("externalIPs");
    } else {
        spec.insert("externalIPs".to_string(), Value::Array(clean_ips));
    }

    if svc.session_affinity.trim() == "ClientIP" {
        spec.insert(
            "sessionAffinity".to_string(),
            Value::String("ClientIP".to_string()),
        );
        if let Ok(timeout) = svc.session_affinity_timeout.trim().parse::<u64>() {
            let cfg = ensure_object_mut(spec, "sessionAffinityConfig");
            let client_ip = ensure_object_mut(cfg, "clientIP");
            client_ip.insert("timeoutSeconds".to_string(), Value::Number(timeout.into()));
        } else {
            spec.remove("sessionAffinityConfig");
        }
    } else {
        spec.insert(
            "sessionAffinity".to_string(),
            Value::String("None".to_string()),
        );
        spec.remove("sessionAffinityConfig");
    }

    let ports_arr: Vec<Value> = svc
        .ports
        .iter()
        .filter_map(|p| {
            let port_num = p.port.trim().parse::<u16>().ok()?;
            let mut p_map = Map::new();
            set_or_remove_trimmed_str(&mut p_map, "name", &p.name);
            let proto = if p.protocol.trim().is_empty() {
                "TCP".to_string()
            } else {
                p.protocol.trim().to_ascii_uppercase()
            };
            p_map.insert("protocol".to_string(), Value::String(proto));
            p_map.insert("port".to_string(), Value::Number(port_num.into()));

            let target = p.target_port.trim();
            if !target.is_empty() {
                if target.bytes().all(|b| b.is_ascii_digit()) {
                    if let Ok(tp_num) = target.parse::<u16>() {
                        p_map.insert("targetPort".to_string(), Value::Number(tp_num.into()));
                    }
                } else {
                    p_map.insert("targetPort".to_string(), Value::String(target.to_string()));
                }
            }

            if supports_node_port && let Ok(np_num) = p.node_port.trim().parse::<u16>() {
                p_map.insert("nodePort".to_string(), Value::Number(np_num.into()));
            }

            set_or_remove_trimmed_str(&mut p_map, "appProtocol", &p.app_protocol);
            Some(Value::Object(p_map))
        })
        .collect();

    if ports_arr.is_empty() {
        spec.remove("ports");
    } else {
        spec.insert("ports".to_string(), Value::Array(ports_arr));
    }
}

pub(super) fn validate_service_form(svc: &ServiceFormValues) -> Option<String> {
    let svc_type = svc.service_type.trim();
    if svc_type == "ExternalName" && !is_valid_host(&svc.external_name) {
        return Some(
            "ExternalName services require a valid external hostname (e.g. db.example.com)."
                .to_string(),
        );
    }

    if svc.session_affinity.trim() == "ClientIP" {
        let timeout = svc.session_affinity_timeout.trim();
        if !timeout.is_empty()
            && !timeout
                .parse::<u32>()
                .is_ok_and(|secs| (1..=86400).contains(&secs))
        {
            return Some(
                "Session affinity timeout must be an integer between 1 and 86400 seconds."
                    .to_string(),
            );
        }
    }

    for ip in &svc.external_ips {
        let trimmed = ip.trim();
        if !trimmed.is_empty() && trimmed.parse::<IpAddr>().is_err() {
            return Some(format!(
                "External IP '{trimmed}' is not a valid IP address."
            ));
        }
    }

    let supports_node_port = matches!(svc_type, "NodePort" | "LoadBalancer");
    let multi_port = svc.ports.len() > 1;
    let mut seen_names: HashSet<String> = HashSet::new();
    let mut seen_port_protos: HashSet<(u16, String)> = HashSet::new();
    let mut seen_node_ports: HashSet<u16> = HashSet::new();

    for (idx, p) in svc.ports.iter().enumerate() {
        let row = idx + 1;
        let name = p.name.trim();
        if name.is_empty() {
            if multi_port {
                return Some(format!(
                    "Port #{row}: name is required when multiple ports are defined."
                ));
            }
        } else {
            if !is_valid_k8s_label(name) {
                return Some(format!(
                    "Port #{row}: name '{name}' must be a valid RFC 1123 DNS label."
                ));
            }
            if !seen_names.insert(name.to_ascii_lowercase()) {
                return Some(format!("Duplicate port name '{name}'."));
            }
        }

        if !is_valid_port(&p.port) {
            return Some(format!(
                "Port #{row}: port '{}' must be an integer between 1 and 65535.",
                p.port
            ));
        }
        let port_num = p.port.trim().parse::<u16>().unwrap_or(0);
        let proto = if p.protocol.trim().is_empty() {
            "TCP".to_string()
        } else {
            p.protocol.trim().to_ascii_uppercase()
        };
        if !matches!(proto.as_str(), "TCP" | "UDP" | "SCTP") {
            return Some(format!(
                "Port #{row}: protocol '{}' must be TCP, UDP, or SCTP.",
                p.protocol
            ));
        }
        if !seen_port_protos.insert((port_num, proto.clone())) {
            return Some(format!("Duplicate service port {port_num}/{proto}."));
        }

        if !p.target_port.trim().is_empty() && !is_valid_service_port_ref(&p.target_port) {
            return Some(format!(
                "Port #{row}: targetPort '{}' must be a port number (1-65535) or valid DNS label.",
                p.target_port
            ));
        }

        if supports_node_port && !p.node_port.trim().is_empty() {
            if !is_valid_port(&p.node_port) {
                return Some(format!(
                    "Port #{row}: nodePort '{}' must be an integer between 1 and 65535.",
                    p.node_port
                ));
            }
            let np = p.node_port.trim().parse::<u16>().unwrap_or(0);
            if !seen_node_ports.insert(np) {
                return Some(format!("Duplicate nodePort {np}."));
            }
        }
    }

    None
}

pub(super) fn extract_ingress_form(
    meta: Option<&Map<String, Value>>,
    spec: Option<&Map<String, Value>>,
) -> IngressFormValues {
    let (default_backend_service_name, default_backend_service_port) = extract_service_backend(
        spec.and_then(|s| s.get("defaultBackend"))
            .and_then(Value::as_object),
    );

    let rules = spec
        .and_then(|s| s.get("rules"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_object)
                .map(|r| {
                    let host = non_empty_str(Some(r), "host");
                    let paths = r
                        .get("http")
                        .and_then(Value::as_object)
                        .and_then(|http| http.get("paths"))
                        .and_then(Value::as_array)
                        .map(|p_arr| {
                            p_arr
                                .iter()
                                .filter_map(Value::as_object)
                                .map(|p| {
                                    let (service_name, service_port) = extract_service_backend(
                                        p.get("backend").and_then(Value::as_object),
                                    );
                                    IngressPathEntry {
                                        path: non_empty_str(Some(p), "path"),
                                        path_type: str_or_default(Some(p), "pathType", "Prefix"),
                                        service_name,
                                        service_port,
                                    }
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    IngressRuleGroupEntry { host, paths }
                })
                .collect()
        })
        .unwrap_or_default();

    let tls = spec
        .and_then(|s| s.get("tls"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_object)
                .map(|t| IngressTlsEntry {
                    secret_name: non_empty_str(Some(t), "secretName"),
                    hosts: value_to_string_vec(t.get("hosts")).join(", "),
                })
                .collect()
        })
        .unwrap_or_default();

    IngressFormValues {
        ingress_class_name: non_empty_str(spec, "ingressClassName"),
        default_backend_service_name,
        default_backend_service_port,
        rules,
        tls,
        labels: map_to_kv_entries(meta.and_then(|m| m.get("labels"))),
        annotations: map_to_kv_entries(meta.and_then(|m| m.get("annotations"))),
    }
}

pub(super) fn apply_ingress_form(root: &mut Map<String, Value>, ing: &IngressFormValues) {
    apply_meta_labels_annotations(root, &ing.labels, &ing.annotations);
    let spec = ensure_object_mut(root, "spec");

    set_or_remove_trimmed_str(spec, "ingressClassName", &ing.ingress_class_name);

    if ing.default_backend_service_name.trim().is_empty() {
        spec.remove("defaultBackend");
    } else {
        spec.insert(
            "defaultBackend".to_string(),
            build_service_backend(
                &ing.default_backend_service_name,
                &ing.default_backend_service_port,
            ),
        );
    }

    let rules_arr: Vec<Value> = ing
        .rules
        .iter()
        .filter_map(|group| {
            let paths_arr: Vec<Value> = group
                .paths
                .iter()
                .filter(|p| !p.path.trim().is_empty() || !p.service_name.trim().is_empty())
                .map(|p| {
                    let mut path_obj = Map::new();
                    path_obj.insert("path".to_string(), Value::String(p.path.trim().to_string()));
                    let pt = if p.path_type.trim().is_empty() {
                        "Prefix"
                    } else {
                        p.path_type.trim()
                    };
                    path_obj.insert("pathType".to_string(), Value::String(pt.to_string()));
                    path_obj.insert(
                        "backend".to_string(),
                        build_service_backend(&p.service_name, &p.service_port),
                    );
                    Value::Object(path_obj)
                })
                .collect();

            let host = group.host.trim();
            if host.is_empty() && paths_arr.is_empty() {
                return None;
            }
            let mut rule_obj = Map::new();
            if !host.is_empty() {
                rule_obj.insert("host".to_string(), Value::String(host.to_string()));
            }
            if !paths_arr.is_empty() {
                let mut http = Map::new();
                http.insert("paths".to_string(), Value::Array(paths_arr));
                rule_obj.insert("http".to_string(), Value::Object(http));
            }
            Some(Value::Object(rule_obj))
        })
        .collect();

    if rules_arr.is_empty() {
        spec.remove("rules");
    } else {
        spec.insert("rules".to_string(), Value::Array(rules_arr));
    }

    let tls_arr: Vec<Value> = ing
        .tls
        .iter()
        .filter_map(|row| {
            let secret = row.secret_name.trim();
            let hosts: Vec<Value> = row
                .hosts
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| Value::String(s.to_string()))
                .collect();
            if secret.is_empty() && hosts.is_empty() {
                return None;
            }
            let mut tls_obj = Map::new();
            if !secret.is_empty() {
                tls_obj.insert("secretName".to_string(), Value::String(secret.to_string()));
            }
            if !hosts.is_empty() {
                tls_obj.insert("hosts".to_string(), Value::Array(hosts));
            }
            Some(Value::Object(tls_obj))
        })
        .collect();

    if tls_arr.is_empty() {
        spec.remove("tls");
    } else {
        spec.insert("tls".to_string(), Value::Array(tls_arr));
    }
}

pub(super) fn validate_ingress_form(ing: &IngressFormValues) -> Option<String> {
    if !ing.ingress_class_name.trim().is_empty() && !is_valid_k8s_name(&ing.ingress_class_name) {
        return Some(format!(
            "IngressClass name '{}' must be a valid Kubernetes RFC 1123 name.",
            ing.ingress_class_name
        ));
    }

    if !ing.default_backend_service_name.trim().is_empty() {
        if !is_valid_k8s_name(&ing.default_backend_service_name) {
            return Some(format!(
                "Default backend service '{}' must be a valid Kubernetes name.",
                ing.default_backend_service_name
            ));
        }
        if !is_valid_service_port_ref(&ing.default_backend_service_port) {
            return Some(format!(
                "Default backend port '{}' must be a port number (1-65535) or valid DNS label.",
                ing.default_backend_service_port
            ));
        }
    }

    let mut seen_hosts: HashSet<String> = HashSet::new();
    for (g_idx, group) in ing.rules.iter().enumerate() {
        let g_num = g_idx + 1;
        let host = group.host.trim();
        if !host.is_empty() && !is_valid_host(host) {
            return Some(format!(
                "Rule #{g_num}: host '{host}' must be a valid hostname (e.g. app.example.com or *.example.com)."
            ));
        }
        if !seen_hosts.insert(host.to_ascii_lowercase()) {
            let display = if host.is_empty() { "<default>" } else { host };
            return Some(format!("Duplicate ingress rule host '{display}'."));
        }

        let mut seen_paths: HashSet<String> = HashSet::new();
        for (p_idx, p) in group.paths.iter().enumerate() {
            let p_num = p_idx + 1;
            let path = p.path.trim();
            if path.is_empty() || !path.starts_with('/') {
                return Some(format!(
                    "Rule #{g_num} path #{p_num}: path must start with '/'."
                ));
            }
            if !seen_paths.insert(path.to_string()) {
                return Some(format!("Rule #{g_num}: duplicate path '{path}'."));
            }
            if !matches!(
                p.path_type.trim(),
                "Prefix" | "Exact" | "ImplementationSpecific"
            ) {
                return Some(format!(
                    "Rule #{g_num} path #{p_num}: pathType '{}' must be Prefix, Exact, or ImplementationSpecific.",
                    p.path_type
                ));
            }
            if !is_valid_k8s_name(&p.service_name) {
                return Some(format!(
                    "Rule #{g_num} path #{p_num}: service name '{}' must be a valid Kubernetes name.",
                    p.service_name
                ));
            }
            if !is_valid_service_port_ref(&p.service_port) {
                return Some(format!(
                    "Rule #{g_num} path #{p_num}: service port '{}' must be a port number (1-65535) or valid DNS label.",
                    p.service_port
                ));
            }
        }
    }

    for (t_idx, row) in ing.tls.iter().enumerate() {
        let t_num = t_idx + 1;
        if !row.secret_name.trim().is_empty() && !is_valid_k8s_name(&row.secret_name) {
            return Some(format!(
                "TLS #{t_num}: secretName '{}' must be a valid Kubernetes name.",
                row.secret_name
            ));
        }
        for host in row
            .hosts
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if !is_valid_host(host) {
                return Some(format!(
                    "TLS #{t_num}: host '{host}' must be a valid hostname."
                ));
            }
        }
    }

    None
}

#[cfg(test)]
#[path = "../../tests/edit_forms_network.rs"]
mod tests;
