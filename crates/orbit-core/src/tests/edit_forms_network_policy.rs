use serde_json::json;

use crate::kubernetes::edit_forms::{
    EditFormModel, EditMode, KeyValueEntry, NetworkPolicyPeerEntry, NetworkPolicyPortEntry,
    NetworkPolicyRuleEntry, apply_edit_form, extract_edit_form, format_editable_resource_yaml,
    transition_edit_mode, validate_edit_form,
};

#[test]
fn test_extract_and_apply_network_policy_round_trip() {
    let np = json!({
        "apiVersion": "networking.k8s.io/v1",
        "kind": "NetworkPolicy",
        "metadata": {
            "name": "api-netpol",
            "namespace": "prod",
            "uid": "np-uid-1",
            "resourceVersion": "77",
            "labels": { "tier": "backend" },
            "annotations": { "policy.io/owner": "secops" }
        },
        "spec": {
            "podSelector": {
                "matchLabels": { "app": "api" },
                "matchExpressions": [
                    { "key": "env", "operator": "In", "values": ["prod"] }
                ]
            },
            "policyTypes": ["Ingress", "Egress"],
            "ingress": [
                {
                    "from": [
                        {
                            "podSelector": {
                                "matchLabels": { "app": "frontend" },
                                "matchExpressions": [
                                    { "key": "version", "operator": "Exists" }
                                ]
                            },
                            "namespaceSelector": {
                                "matchLabels": { "team": "web" },
                                "matchExpressions": [
                                    { "key": "zone", "operator": "NotIn", "values": ["sandbox"] }
                                ]
                            }
                        },
                        {
                            "ipBlock": {
                                "cidr": "10.0.0.0/8",
                                "except": ["10.0.1.0/24", "10.0.2.0/24"]
                            }
                        }
                    ],
                    "ports": [
                        { "protocol": "TCP", "port": 8080, "endPort": 8090 }
                    ]
                }
            ],
            "egress": [
                {
                    "to": [
                        { "ipBlock": { "cidr": "192.168.0.0/16" } }
                    ],
                    "ports": [
                        { "protocol": "UDP", "port": "dns" }
                    ]
                }
            ]
        },
        "status": {
            "conditions": [{ "type": "Ready", "status": "True" }]
        }
    });

    let mut form = extract_edit_form("NetworkPolicy", &np);
    match &mut form {
        EditFormModel::NetworkPolicy(v) => {
            assert_eq!(v.pod_selector.len(), 1);
            assert_eq!(v.pod_selector[0].key, "app");
            assert_eq!(v.pod_selector[0].value, "api");
            assert!(v.policy_ingress);
            assert!(v.policy_egress);

            assert_eq!(v.ingress_rules.len(), 1);
            assert_eq!(v.ingress_rules[0].peers.len(), 2);
            assert_eq!(
                v.ingress_rules[0].peers[0].pod_selector[0].value,
                "frontend"
            );
            assert_eq!(
                v.ingress_rules[0].peers[0].namespace_selector[0].value,
                "web"
            );
            assert!(
                v.ingress_rules[0].peers[0]
                    .preserved_pod_match_expressions
                    .is_some()
            );
            assert!(
                v.ingress_rules[0].peers[0]
                    .preserved_ns_match_expressions
                    .is_some()
            );
            assert_eq!(v.ingress_rules[0].peers[1].ip_block_cidr, "10.0.0.0/8");
            assert_eq!(
                v.ingress_rules[0].peers[1].ip_block_except,
                vec!["10.0.1.0/24", "10.0.2.0/24"]
            );
            assert_eq!(v.ingress_rules[0].ports[0].protocol, "TCP");
            assert_eq!(v.ingress_rules[0].ports[0].port, "8080");
            assert_eq!(v.ingress_rules[0].ports[0].end_port, "8090");

            assert_eq!(v.egress_rules.len(), 1);
            assert_eq!(v.egress_rules[0].peers[0].ip_block_cidr, "192.168.0.0/16");
            assert_eq!(v.egress_rules[0].ports[0].protocol, "UDP");
            assert_eq!(v.egress_rules[0].ports[0].port, "dns");

            // Mutate edited fields
            v.pod_selector.push(KeyValueEntry {
                key: "role".to_string(),
                value: "gateway".to_string(),
            });
            v.ingress_rules[0].ports[0].end_port = "8095".to_string();
            v.egress_rules[0].ports.push(NetworkPolicyPortEntry {
                protocol: "TCP".to_string(),
                port: "443".to_string(),
                end_port: String::new(),
            });
            v.labels.push(KeyValueEntry {
                key: "managed".to_string(),
                value: "orbit".to_string(),
            });
        }
        other => panic!("expected NetworkPolicy, got {other:?}"),
    }

    assert!(validate_edit_form(&form).is_none());
    let updated = apply_edit_form(&np, &form);

    // Server metadata and status preserved
    assert_eq!(updated["metadata"]["uid"], "np-uid-1");
    assert_eq!(updated["metadata"]["resourceVersion"], "77");
    assert_eq!(updated["metadata"]["labels"]["managed"], "orbit");
    assert_eq!(updated["status"]["conditions"][0]["type"], "Ready");

    // spec.podSelector.matchExpressions preserved alongside updated matchLabels
    assert_eq!(updated["spec"]["podSelector"]["matchLabels"]["app"], "api");
    assert_eq!(
        updated["spec"]["podSelector"]["matchLabels"]["role"],
        "gateway"
    );
    assert_eq!(
        updated["spec"]["podSelector"]["matchExpressions"][0]["key"],
        "env"
    );

    // Peer matchExpressions preserved
    assert_eq!(
        updated["spec"]["ingress"][0]["from"][0]["podSelector"]["matchExpressions"][0]["key"],
        "version"
    );
    assert_eq!(
        updated["spec"]["ingress"][0]["from"][0]["namespaceSelector"]["matchExpressions"][0]["key"],
        "zone"
    );

    // Updated ports
    assert_eq!(updated["spec"]["ingress"][0]["ports"][0]["port"], 8080);
    assert_eq!(updated["spec"]["ingress"][0]["ports"][0]["endPort"], 8095);
    assert_eq!(updated["spec"]["egress"][0]["ports"][0]["port"], "dns");
    assert_eq!(updated["spec"]["egress"][0]["ports"][1]["port"], 443);

    // Bidirectional YAML transition
    let yaml = format_editable_resource_yaml(&updated).expect("np yaml");
    let edited_yaml = yaml.replace("endPort: 8095", "endPort: 8099");
    let transition =
        transition_edit_mode(EditMode::Form, "NetworkPolicy", &updated, &edited_yaml).expect("ok");
    match transition.form_model {
        Some(EditFormModel::NetworkPolicy(v)) => {
            assert_eq!(v.ingress_rules[0].ports[0].end_port, "8099");
        }
        other => panic!("expected NetworkPolicy form, got {other:?}"),
    }
}

#[test]
fn test_network_policy_validation_ports_and_cidrs() {
    let base = json!({
        "apiVersion": "networking.k8s.io/v1",
        "kind": "NetworkPolicy",
        "metadata": { "name": "val-np", "namespace": "default" },
        "spec": { "podSelector": {} }
    });

    let make_form = |rules: Vec<NetworkPolicyRuleEntry>| {
        let mut form = extract_edit_form("NetworkPolicy", &base);
        if let EditFormModel::NetworkPolicy(ref mut v) = form {
            v.ingress_rules = rules;
        }
        form
    };

    // Invalid numeric ports: 0 and 70000
    for bad_port in ["0", "70000", "-bad", "bad--name", "1234567890123456"] {
        let form = make_form(vec![NetworkPolicyRuleEntry {
            peers: vec![],
            ports: vec![NetworkPolicyPortEntry {
                protocol: "TCP".to_string(),
                port: bad_port.to_string(),
                end_port: String::new(),
            }],
        }]);
        assert!(
            validate_edit_form(&form).is_some(),
            "expected port '{bad_port}' to fail validation"
        );
    }

    // endPort without numeric port (named port or empty port)
    let named_with_end = make_form(vec![NetworkPolicyRuleEntry {
        peers: vec![],
        ports: vec![NetworkPolicyPortEntry {
            protocol: "TCP".to_string(),
            port: "http".to_string(),
            end_port: "8080".to_string(),
        }],
    }]);
    assert!(validate_edit_form(&named_with_end).is_some());

    // endPort < port
    let reversed_range = make_form(vec![NetworkPolicyRuleEntry {
        peers: vec![],
        ports: vec![NetworkPolicyPortEntry {
            protocol: "TCP".to_string(),
            port: "9000".to_string(),
            end_port: "8000".to_string(),
        }],
    }]);
    assert!(validate_edit_form(&reversed_range).is_some());

    // Malformed CIDRs
    for bad_cidr in ["10.0.0.1", "10.0.0.0/33", "not-an-ip/24", "2001:db8::/129"] {
        let form = make_form(vec![NetworkPolicyRuleEntry {
            peers: vec![NetworkPolicyPeerEntry {
                ip_block_cidr: bad_cidr.to_string(),
                ..Default::default()
            }],
            ports: vec![],
        }]);
        assert!(
            validate_edit_form(&form).is_some(),
            "expected CIDR '{bad_cidr}' to fail validation"
        );
    }

    // except without cidr
    let except_no_cidr = make_form(vec![NetworkPolicyRuleEntry {
        peers: vec![NetworkPolicyPeerEntry {
            ip_block_cidr: String::new(),
            ip_block_except: vec!["10.0.1.0/24".to_string()],
            ..Default::default()
        }],
        ports: vec![],
    }]);
    assert!(validate_edit_form(&except_no_cidr).is_some());

    // except with mismatched IP family (IPv4 cidr + IPv6 except)
    let family_mismatch = make_form(vec![NetworkPolicyRuleEntry {
        peers: vec![NetworkPolicyPeerEntry {
            ip_block_cidr: "10.0.0.0/8".to_string(),
            ip_block_except: vec!["2001:db8::/32".to_string()],
            ..Default::default()
        }],
        ports: vec![],
    }]);
    assert!(validate_edit_form(&family_mismatch).is_some());

    // Valid IPv4, IPv6, named port, and port range pass
    let valid_form = make_form(vec![NetworkPolicyRuleEntry {
        peers: vec![
            NetworkPolicyPeerEntry {
                ip_block_cidr: "10.0.0.0/8".to_string(),
                ip_block_except: vec!["10.1.0.0/16".to_string()],
                ..Default::default()
            },
            NetworkPolicyPeerEntry {
                ip_block_cidr: "2001:db8::/32".to_string(),
                ip_block_except: vec!["2001:db8:1::/48".to_string()],
                ..Default::default()
            },
        ],
        ports: vec![
            NetworkPolicyPortEntry {
                protocol: "TCP".to_string(),
                port: "http".to_string(),
                end_port: String::new(),
            },
            NetworkPolicyPortEntry {
                protocol: "SCTP".to_string(),
                port: "30000".to_string(),
                end_port: "30100".to_string(),
            },
        ],
    }]);
    assert!(validate_edit_form(&valid_form).is_none());
}

#[test]
fn test_network_policy_preserves_empty_peer_selectors_and_rejects_ipblock_selector_mix() {
    let np = json!({
        "apiVersion": "networking.k8s.io/v1",
        "kind": "NetworkPolicy",
        "metadata": { "name": "same-ns-only", "namespace": "prod" },
        "spec": {
            "podSelector": {},
            "policyTypes": ["Ingress"],
            "ingress": [
                { "from": [{ "podSelector": {} }] },
                { "from": [{ "namespaceSelector": {} }] },
                { "from": [{ "namespaceSelector": {}, "podSelector": { "matchLabels": { "app": "api" } } }] }
            ]
        }
    });

    let form = extract_edit_form("NetworkPolicy", &np);
    assert!(validate_edit_form(&form).is_none());
    let updated = apply_edit_form(&np, &form);

    // Critical: empty podSelector: {} and namespaceSelector: {} must NOT be dropped
    assert_eq!(
        updated["spec"]["ingress"][0]["from"],
        json!([{ "podSelector": {} }])
    );
    assert_eq!(
        updated["spec"]["ingress"][1]["from"],
        json!([{ "namespaceSelector": {} }])
    );
    assert_eq!(
        updated["spec"]["ingress"][2]["from"],
        json!([{ "namespaceSelector": {}, "podSelector": { "matchLabels": { "app": "api" } } }])
    );

    // Mutual exclusion: ipBlock cannot be combined with podSelector or namespaceSelector
    let mut mixed = extract_edit_form("NetworkPolicy", &np);
    if let EditFormModel::NetworkPolicy(ref mut v) = mixed {
        v.ingress_rules[0].peers[0].ip_block_cidr = "10.0.0.0/8".to_string();
    }
    assert!(validate_edit_form(&mixed).is_some());
}
