use std::collections::BTreeMap;

use k8s_openapi::apiextensions_apiserver::pkg::apis::apiextensions::v1::{
    CustomResourceColumnDefinition, CustomResourceDefinition, CustomResourceDefinitionNames,
    CustomResourceDefinitionSpec, CustomResourceDefinitionVersion, CustomResourceValidation,
    JSONSchemaProps,
};
use k8s_openapi::apimachinery::pkg::apis::meta::v1::{ObjectMeta, Time};
use kube::api::DynamicObject;
use serde_json::json;

use super::*;
use crate::config::OrbitConfig;
use crate::kubernetes::manager::KubeManager;

fn sample_crd() -> CustomResourceDefinition {
    let mut spec_props = BTreeMap::new();
    spec_props.insert(
        "secretName".to_string(),
        JSONSchemaProps {
            type_: Some("string".to_string()),
            description: Some("Target secret name".to_string()),
            ..Default::default()
        },
    );
    spec_props.insert(
        "dnsNames".to_string(),
        JSONSchemaProps {
            type_: Some("array".to_string()),
            description: Some("DNS names for the certificate".to_string()),
            ..Default::default()
        },
    );

    let mut root_props = BTreeMap::new();
    root_props.insert(
        "spec".to_string(),
        JSONSchemaProps {
            type_: Some("object".to_string()),
            properties: Some(spec_props),
            required: Some(vec!["secretName".to_string()]),
            ..Default::default()
        },
    );

    CustomResourceDefinition {
        metadata: ObjectMeta {
            name: Some("certificates.cert-manager.io".to_string()),
            creation_timestamp: Some(Time(chrono::Utc::now() - chrono::Duration::hours(3))),
            ..Default::default()
        },
        spec: CustomResourceDefinitionSpec {
            group: "cert-manager.io".to_string(),
            names: CustomResourceDefinitionNames {
                kind: "Certificate".to_string(),
                plural: "certificates".to_string(),
                singular: Some("certificate".to_string()),
                short_names: Some(vec!["cert".to_string(), "certs".to_string()]),
                ..Default::default()
            },
            scope: "Namespaced".to_string(),
            versions: vec![
                CustomResourceDefinitionVersion {
                    name: "v1alpha2".to_string(),
                    served: true,
                    storage: false,
                    deprecated: Some(true),
                    deprecation_warning: Some("v1alpha2 is deprecated".to_string()),
                    ..Default::default()
                },
                CustomResourceDefinitionVersion {
                    name: "v1".to_string(),
                    served: true,
                    storage: true,
                    additional_printer_columns: Some(vec![
                        CustomResourceColumnDefinition {
                            name: "Ready".to_string(),
                            type_: "string".to_string(),
                            json_path: r#".status.conditions[?(@.type=="Ready")].status"#.to_string(),
                            priority: Some(0),
                            ..Default::default()
                        },
                        CustomResourceColumnDefinition {
                            name: "Secret".to_string(),
                            type_: "string".to_string(),
                            json_path: ".spec.secretName".to_string(),
                            priority: Some(0),
                            ..Default::default()
                        },
                    ]),
                    schema: Some(CustomResourceValidation {
                        open_api_v3_schema: Some(JSONSchemaProps {
                            type_: Some("object".to_string()),
                            properties: Some(root_props),
                            ..Default::default()
                        }),
                    }),
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
        status: None,
    }
}

#[test]
fn crd_to_info_extracts_preferred_version_columns_and_schema() {
    let info = crd_to_info(&sample_crd());
    assert_eq!(info.name, "certificates.cert-manager.io");
    assert_eq!(info.group, "cert-manager.io");
    assert_eq!(info.kind, "Certificate");
    assert_eq!(info.plural, "certificates");
    assert_eq!(info.singular, "certificate");
    assert_eq!(info.short_names, vec!["cert", "certs"]);
    assert_eq!(info.scope, CrdScope::Namespaced);
    assert_eq!(info.preferred_version, "v1");
    assert_eq!(info.versions.len(), 2);

    let v1 = info.preferred_version_info().expect("v1 should exist");
    assert!(v1.storage);
    assert_eq!(v1.printer_columns.len(), 2);
    assert_eq!(v1.printer_columns[0].name, "Ready");
    assert_eq!(v1.schema_properties.len(), 2);
    assert!(v1
        .schema_properties
        .iter()
        .any(|p| p.name == "secretName" && p.required && p.property_type == "string"));
}

#[test]
fn evaluate_json_path_supports_nested_brackets_indices_filters_and_dates() {
    let two_hours_ago = (chrono::Utc::now() - chrono::Duration::hours(2)).to_rfc3339();
    let doc = json!({
        "metadata": {
            "name": "tls-cert",
            "creationTimestamp": two_hours_ago,
            "annotations": {
                "cert-manager.io/issuer": "letsencrypt-prod"
            }
        },
        "spec": {
            "secretName": "tls-secret",
            "dnsNames": ["example.com", "www.example.com"]
        },
        "status": {
            "conditions": [
                { "type": "Issuing", "status": "False" },
                { "type": "Ready", "status": "True" }
            ]
        }
    });

    assert_eq!(evaluate_json_path(&doc, ".spec.secretName", "string"), "tls-secret");
    assert_eq!(evaluate_json_path(&doc, ".spec.dnsNames[0]", "string"), "example.com");
    assert_eq!(
        evaluate_json_path(&doc, ".spec.dnsNames", "string"),
        "example.com, www.example.com"
    );
    assert_eq!(
        evaluate_json_path(&doc, ".metadata.annotations['cert-manager.io/issuer']", "string"),
        "letsencrypt-prod"
    );
    assert_eq!(
        evaluate_json_path(&doc, r#".status.conditions[?(@.type=="Ready")].status"#, "string"),
        "True"
    );
    assert_eq!(
        evaluate_json_path(&doc, ".metadata.creationTimestamp", "date"),
        "2h"
    );
    assert_eq!(evaluate_json_path(&doc, ".status.missing.field", "string"), "-");
}

#[test]
fn dynamic_object_to_item_aligns_printer_columns() {
    let raw = json!({
        "apiVersion": "cert-manager.io/v1",
        "kind": "Certificate",
        "metadata": {
            "name": "app-tls",
            "namespace": "default",
            "uid": "uid-123"
        },
        "spec": {
            "secretName": "app-tls-secret"
        },
        "status": {
            "conditions": [
                { "type": "Ready", "status": "True" }
            ]
        }
    });
    let obj: DynamicObject = serde_json::from_value(raw).expect("valid dynamic object");
    let columns = vec![
        CrdPrinterColumn {
            name: "Ready".to_string(),
            column_type: "string".to_string(),
            json_path: r#".status.conditions[?(@.type=="Ready")].status"#.to_string(),
            description: None,
            priority: 0,
        },
        CrdPrinterColumn {
            name: "Secret".to_string(),
            column_type: "string".to_string(),
            json_path: ".spec.secretName".to_string(),
            description: None,
            priority: 0,
        },
    ];

    let item = dynamic_object_to_item(&obj, &columns);
    assert_eq!(item.name, "app-tls");
    assert_eq!(item.namespace.as_deref(), Some("default"));
    assert_eq!(item.uid, "uid-123");
    assert_eq!(item.column_values, vec!["True", "app-tls-secret"]);
}

#[test]
fn classify_crd_error_identifies_forbidden() {
    let err = kube::Error::Api(kube::error::ErrorResponse {
        status: "Failure".to_string(),
        message: "customresourcedefinitions.apiextensions.k8s.io is forbidden".to_string(),
        reason: "Forbidden".to_string(),
        code: 403,
    });
    let classified = classify_crd_error(err);
    assert!(classified.is_forbidden());
    assert!(classified.message().contains("forbidden"));
}

#[test]
fn kube_manager_crd_cache_isolates_and_invalidates_per_cluster() {
    let mut manager = KubeManager::new_empty(OrbitConfig::default());
    let crd = crd_to_info(&sample_crd());
    manager.set_cached_crds("cluster-a".to_string(), vec![crd.clone()]);
    assert_eq!(manager.cached_crds("cluster-a").map(Vec::len), Some(1));
    assert!(manager.cached_crds("cluster-b").is_none());

    manager.invalidate_cached_crds("cluster-a");
    assert!(manager.cached_crds("cluster-a").is_none());
}
