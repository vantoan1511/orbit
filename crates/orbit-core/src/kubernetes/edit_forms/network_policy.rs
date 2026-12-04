use std::net::IpAddr;

use serde_json::{Map, Value};

use super::{
    KeyValueEntry, apply_meta_labels_annotations, clean_string_vec, ensure_object_mut,
    int_or_empty_str, is_valid_port, kv_entries_to_map, map_to_kv_entries, non_empty_str,
    set_or_remove_map_field, str_or_default, value_as_string, value_to_string_vec,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkPolicyPortEntry {
    pub protocol: String,
    pub port: String,
    pub end_port: String,
}

impl Default for NetworkPolicyPortEntry {
    fn default() -> Self {
        Self {
            protocol: "TCP".to_string(),
            port: String::new(),
            end_port: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NetworkPolicyPeerEntry {
    pub pod_selector: Vec<KeyValueEntry>,
    pub namespace_selector: Vec<KeyValueEntry>,
    pub ip_block_cidr: String,
    pub ip_block_except: Vec<String>,
    pub pod_selector_present: bool,
    pub namespace_selector_present: bool,
    pub preserved_pod_match_expressions: Option<Value>,
    pub preserved_ns_match_expressions: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NetworkPolicyRuleEntry {
    pub peers: Vec<NetworkPolicyPeerEntry>,
    pub ports: Vec<NetworkPolicyPortEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkPolicyFormValues {
    pub pod_selector: Vec<KeyValueEntry>,
    pub policy_ingress: bool,
    pub policy_egress: bool,
    pub ingress_rules: Vec<NetworkPolicyRuleEntry>,
    pub egress_rules: Vec<NetworkPolicyRuleEntry>,
    pub labels: Vec<KeyValueEntry>,
    pub annotations: Vec<KeyValueEntry>,
}

fn parse_cidr(cidr: &str) -> Option<(IpAddr, u8)> {
    let (ip_str, prefix_str) = cidr.trim().split_once('/')?;
    let ip = ip_str.parse::<IpAddr>().ok()?;
    let prefix = prefix_str.parse::<u8>().ok()?;
    let max_prefix = match ip {
        IpAddr::V4(_) => 32,
        IpAddr::V6(_) => 128,
    };
    if prefix <= max_prefix {
        Some((ip, prefix))
    } else {
        None
    }
}

pub fn is_valid_cidr(cidr: &str) -> bool {
    parse_cidr(cidr).is_some()
}

fn is_valid_iana_port_name(name: &str) -> bool {
    if name.is_empty() || name.len() > 15 {
        return false;
    }
    let bytes = name.as_bytes();
    if bytes[0] == b'-' || bytes[bytes.len() - 1] == b'-' || name.contains("--") {
        return false;
    }
    let has_letter = bytes.iter().any(|b| b.is_ascii_lowercase());
    has_letter
        && bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
}

pub fn is_valid_np_port(port: &str) -> bool {
    let trimmed = port.trim();
    if trimmed.is_empty() {
        return true;
    }
    if trimmed.bytes().all(|b| b.is_ascii_digit()) {
        is_valid_port(trimmed)
    } else {
        is_valid_iana_port_name(trimmed)
    }
}

fn extract_peer(peer_obj: &Map<String, Value>) -> NetworkPolicyPeerEntry {
    let pod_sel = peer_obj.get("podSelector").and_then(Value::as_object);
    let ns_sel = peer_obj.get("namespaceSelector").and_then(Value::as_object);
    let ip_block = peer_obj.get("ipBlock").and_then(Value::as_object);

    NetworkPolicyPeerEntry {
        pod_selector: map_to_kv_entries(pod_sel.and_then(|s| s.get("matchLabels"))),
        namespace_selector: map_to_kv_entries(ns_sel.and_then(|s| s.get("matchLabels"))),
        ip_block_cidr: non_empty_str(ip_block, "cidr"),
        ip_block_except: value_to_string_vec(ip_block.and_then(|b| b.get("except"))),
        pod_selector_present: pod_sel.is_some(),
        namespace_selector_present: ns_sel.is_some(),
        preserved_pod_match_expressions: pod_sel.and_then(|s| s.get("matchExpressions")).cloned(),
        preserved_ns_match_expressions: ns_sel.and_then(|s| s.get("matchExpressions")).cloned(),
    }
}

fn extract_ports(arr: Option<&Value>) -> Vec<NetworkPolicyPortEntry> {
    arr.and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_object)
                .map(|p| NetworkPolicyPortEntry {
                    protocol: str_or_default(Some(p), "protocol", "TCP"),
                    port: p.get("port").map(value_as_string).unwrap_or_default(),
                    end_port: int_or_empty_str(Some(p), "endPort"),
                })
                .collect()
        })
        .unwrap_or_default()
}

fn extract_rules(arr: Option<&Value>, peer_field: &str) -> Vec<NetworkPolicyRuleEntry> {
    arr.and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_object)
                .map(|rule| {
                    let peers = rule
                        .get(peer_field)
                        .and_then(Value::as_array)
                        .map(|p_arr| {
                            p_arr
                                .iter()
                                .filter_map(Value::as_object)
                                .map(extract_peer)
                                .collect()
                        })
                        .unwrap_or_default();
                    let ports = extract_ports(rule.get("ports"));
                    NetworkPolicyRuleEntry { peers, ports }
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn extract_network_policy_form(
    meta: Option<&Map<String, Value>>,
    spec: Option<&Map<String, Value>>,
) -> NetworkPolicyFormValues {
    let ingress_rules = extract_rules(spec.and_then(|s| s.get("ingress")), "from");
    let egress_rules = extract_rules(spec.and_then(|s| s.get("egress")), "to");

    let policy_types = value_to_string_vec(spec.and_then(|s| s.get("policyTypes")));
    let (policy_ingress, policy_egress) = if policy_types.is_empty() {
        (true, !egress_rules.is_empty())
    } else {
        (
            policy_types.iter().any(|t| t == "Ingress"),
            policy_types.iter().any(|t| t == "Egress"),
        )
    };

    NetworkPolicyFormValues {
        pod_selector: map_to_kv_entries(
            spec.and_then(|s| s.get("podSelector"))
                .and_then(|ps| ps.get("matchLabels")),
        ),
        policy_ingress,
        policy_egress,
        ingress_rules,
        egress_rules,
        labels: map_to_kv_entries(meta.and_then(|m| m.get("labels"))),
        annotations: map_to_kv_entries(meta.and_then(|m| m.get("annotations"))),
    }
}

fn build_selector_obj(
    labels: &[KeyValueEntry],
    preserved_match_expressions: Option<&Value>,
    was_present: bool,
) -> Option<Value> {
    let ml = kv_entries_to_map(labels);
    if ml.is_empty() && preserved_match_expressions.is_none() && !was_present {
        return None;
    }
    let mut sel = Map::new();
    if !ml.is_empty() {
        sel.insert("matchLabels".to_string(), Value::Object(ml));
    }
    if let Some(exprs) = preserved_match_expressions {
        sel.insert("matchExpressions".to_string(), exprs.clone());
    }
    Some(Value::Object(sel))
}

fn build_peer_value(peer: &NetworkPolicyPeerEntry) -> Option<Value> {
    let mut obj = Map::new();
    if let Some(ps) = build_selector_obj(
        &peer.pod_selector,
        peer.preserved_pod_match_expressions.as_ref(),
        peer.pod_selector_present,
    ) {
        obj.insert("podSelector".to_string(), ps);
    }
    if let Some(ns) = build_selector_obj(
        &peer.namespace_selector,
        peer.preserved_ns_match_expressions.as_ref(),
        peer.namespace_selector_present,
    ) {
        obj.insert("namespaceSelector".to_string(), ns);
    }
    let cidr = peer.ip_block_cidr.trim();
    if !cidr.is_empty() {
        let mut ip_block = Map::new();
        ip_block.insert("cidr".to_string(), Value::String(cidr.to_string()));
        let except = clean_string_vec(&peer.ip_block_except);
        if !except.is_empty() {
            ip_block.insert("except".to_string(), Value::Array(except));
        }
        obj.insert("ipBlock".to_string(), Value::Object(ip_block));
    }
    if obj.is_empty() {
        None
    } else {
        Some(Value::Object(obj))
    }
}

fn build_port_value(port: &NetworkPolicyPortEntry) -> Value {
    let mut obj = Map::new();
    let proto = if port.protocol.trim().is_empty() {
        "TCP".to_string()
    } else {
        port.protocol.trim().to_ascii_uppercase()
    };
    obj.insert("protocol".to_string(), Value::String(proto));

    let port_str = port.port.trim();
    if !port_str.is_empty() {
        if port_str.bytes().all(|b| b.is_ascii_digit()) {
            if let Ok(num) = port_str.parse::<u16>() {
                obj.insert("port".to_string(), Value::Number(num.into()));
            }
        } else {
            obj.insert("port".to_string(), Value::String(port_str.to_string()));
        }
    }

    if let Ok(end_num) = port.end_port.trim().parse::<u16>() {
        obj.insert("endPort".to_string(), Value::Number(end_num.into()));
    }

    Value::Object(obj)
}

fn build_rules_array(rules: &[NetworkPolicyRuleEntry], peer_field: &str) -> Vec<Value> {
    rules
        .iter()
        .map(|rule| {
            let mut obj = Map::new();
            let peers: Vec<Value> = rule.peers.iter().filter_map(build_peer_value).collect();
            if !peers.is_empty() {
                obj.insert(peer_field.to_string(), Value::Array(peers));
            }
            let ports: Vec<Value> = rule.ports.iter().map(build_port_value).collect();
            if !ports.is_empty() {
                obj.insert("ports".to_string(), Value::Array(ports));
            }
            Value::Object(obj)
        })
        .collect()
}

pub(super) fn apply_network_policy_form(
    root: &mut Map<String, Value>,
    np: &NetworkPolicyFormValues,
) {
    apply_meta_labels_annotations(root, &np.labels, &np.annotations);
    let spec = ensure_object_mut(root, "spec");

    let pod_sel = ensure_object_mut(spec, "podSelector");
    set_or_remove_map_field(pod_sel, "matchLabels", kv_entries_to_map(&np.pod_selector));

    let mut policy_types = Vec::new();
    if np.policy_ingress {
        policy_types.push(Value::String("Ingress".to_string()));
    }
    if np.policy_egress {
        policy_types.push(Value::String("Egress".to_string()));
    }
    if policy_types.is_empty() {
        spec.remove("policyTypes");
    } else {
        spec.insert("policyTypes".to_string(), Value::Array(policy_types));
    }

    let ingress_arr = build_rules_array(&np.ingress_rules, "from");
    if ingress_arr.is_empty() {
        spec.remove("ingress");
    } else {
        spec.insert("ingress".to_string(), Value::Array(ingress_arr));
    }

    let egress_arr = build_rules_array(&np.egress_rules, "to");
    if egress_arr.is_empty() {
        spec.remove("egress");
    } else {
        spec.insert("egress".to_string(), Value::Array(egress_arr));
    }
}

fn validate_rules(rules: &[NetworkPolicyRuleEntry], direction: &str) -> Option<String> {
    for (r_idx, rule) in rules.iter().enumerate() {
        let r_num = r_idx + 1;
        for (p_idx, peer) in rule.peers.iter().enumerate() {
            let p_num = p_idx + 1;
            let cidr_str = peer.ip_block_cidr.trim();
            let has_except = peer.ip_block_except.iter().any(|e| !e.trim().is_empty());
            let has_selector = peer.pod_selector_present
                || peer.namespace_selector_present
                || peer.preserved_pod_match_expressions.is_some()
                || peer.preserved_ns_match_expressions.is_some()
                || peer.pod_selector.iter().any(|e| !e.key.trim().is_empty())
                || peer
                    .namespace_selector
                    .iter()
                    .any(|e| !e.key.trim().is_empty());

            if (!cidr_str.is_empty() || has_except) && has_selector {
                return Some(format!(
                    "{direction} rule #{r_num} peer #{p_num}: ipBlock cannot be combined with podSelector or namespaceSelector in the same peer."
                ));
            }

            if !cidr_str.is_empty() {
                let Some((cidr_ip, _)) = parse_cidr(cidr_str) else {
                    return Some(format!(
                        "{direction} rule #{r_num} peer #{p_num}: CIDR '{cidr_str}' is invalid (expected e.g. 10.0.0.0/8 or 2001:db8::/32)."
                    ));
                };
                for exc in &peer.ip_block_except {
                    let exc_trimmed = exc.trim();
                    if exc_trimmed.is_empty() {
                        continue;
                    }
                    let Some((exc_ip, _)) = parse_cidr(exc_trimmed) else {
                        return Some(format!(
                            "{direction} rule #{r_num} peer #{p_num}: except CIDR '{exc_trimmed}' is invalid."
                        ));
                    };
                    if exc_ip.is_ipv4() != cidr_ip.is_ipv4() {
                        return Some(format!(
                            "{direction} rule #{r_num} peer #{p_num}: except CIDR '{exc_trimmed}' must match the IP family of '{cidr_str}'."
                        ));
                    }
                }
            } else if has_except {
                return Some(format!(
                    "{direction} rule #{r_num} peer #{p_num}: ipBlock CIDR is required when except CIDRs are specified."
                ));
            }
        }

        for (port_idx, port) in rule.ports.iter().enumerate() {
            let port_num = port_idx + 1;
            let proto = if port.protocol.trim().is_empty() {
                "TCP".to_string()
            } else {
                port.protocol.trim().to_ascii_uppercase()
            };
            if !matches!(proto.as_str(), "TCP" | "UDP" | "SCTP") {
                return Some(format!(
                    "{direction} rule #{r_num} port #{port_num}: protocol '{}' must be TCP, UDP, or SCTP.",
                    port.protocol
                ));
            }
            if !is_valid_np_port(&port.port) {
                return Some(format!(
                    "{direction} rule #{r_num} port #{port_num}: port '{}' must be 1-65535 or a valid IANA port name.",
                    port.port
                ));
            }
            let end_str = port.end_port.trim();
            if !end_str.is_empty() {
                let Some(start_val) = port.port.trim().parse::<u16>().ok().filter(|&n| n >= 1)
                else {
                    return Some(format!(
                        "{direction} rule #{r_num} port #{port_num}: endPort requires a numeric port (1-65535)."
                    ));
                };
                let Some(end_val) = end_str.parse::<u16>().ok().filter(|&n| n >= 1) else {
                    return Some(format!(
                        "{direction} rule #{r_num} port #{port_num}: endPort '{end_str}' must be an integer between 1 and 65535."
                    ));
                };
                if end_val < start_val {
                    return Some(format!(
                        "{direction} rule #{r_num} port #{port_num}: endPort ({end_val}) must be >= port ({start_val})."
                    ));
                }
            }
        }
    }
    None
}

pub(super) fn validate_network_policy_form(np: &NetworkPolicyFormValues) -> Option<String> {
    validate_rules(&np.ingress_rules, "Ingress")
        .or_else(|| validate_rules(&np.egress_rules, "Egress"))
}

#[cfg(test)]
#[path = "../../tests/edit_forms_network_policy.rs"]
mod tests;
