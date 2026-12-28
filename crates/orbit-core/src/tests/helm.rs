use std::io::Write;

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use flate2::write::GzEncoder;
use flate2::Compression;
use serde_json::json;

use crate::helm::codec::{decode_release_payload, parse_release_name_and_revision};
use crate::helm::reader::{
    classify_helm_error, detail_from_storage_objects, summaries_from_storage_objects,
    RawHelmStorageObject,
};
use crate::helm::values::{coalesce_values, format_values_yaml};
use crate::helm::{HelmError, HelmStorageDriver};

fn encode_gzip_base64(json_value: &serde_json::Value) -> Vec<u8> {
    let raw_json = serde_json::to_vec(json_value).expect("serialize fixture json");
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&raw_json).expect("write gzip");
    let compressed = encoder.finish().expect("finish gzip");
    BASE64_STANDARD.encode(compressed).into_bytes()
}

#[test]
fn decode_release_payload_handles_gzip_base64_v3_payload() {
    let fixture = json!({
        "name": "ingress-nginx",
        "namespace": "ingress",
        "version": 5,
        "info": {
            "first_deployed": "2026-08-12T09:14:22Z",
            "last_deployed": "2026-12-28T11:52:08Z",
            "description": "Upgrade complete",
            "status": "deployed",
            "notes": "The ingress-nginx controller has been installed."
        },
        "chart": {
            "metadata": {
                "name": "ingress-nginx",
                "version": "4.11.0",
                "appVersion": "1.11.2"
            },
            "values": {
                "controller": {
                    "replicaCount": 1
                }
            }
        },
        "config": {
            "controller": {
                "replicaCount": 3
            }
        },
        "manifest": "---\napiVersion: v1\nkind: ServiceAccount\n"
    });

    let payload = encode_gzip_base64(&fixture);
    let decoded = decode_release_payload(&payload).expect("decode gzip payload");

    assert_eq!(decoded.name, "ingress-nginx");
    assert_eq!(decoded.namespace, "ingress");
    assert_eq!(decoded.version, 5);
    assert_eq!(decoded.chart.metadata.name, "ingress-nginx");
    assert_eq!(decoded.chart.metadata.version, "4.11.0");
    assert_eq!(decoded.chart.metadata.app_version, "1.11.2");
    assert_eq!(decoded.info.status, "deployed");
    assert_eq!(
        decoded.info.notes,
        "The ingress-nginx controller has been installed."
    );
    assert!(decoded.manifest.contains("kind: ServiceAccount"));
}

#[test]
fn decode_release_payload_handles_uncompressed_base64_json() {
    let fixture = json!({
        "name": "redis-cache",
        "namespace": "cache",
        "version": 1,
        "info": { "status": "deployed" },
        "chart": { "metadata": { "name": "redis", "version": "19.6.1", "appVersion": "7.2.5" } }
    });
    let encoded = BASE64_STANDARD.encode(serde_json::to_vec(&fixture).expect("json"));
    let with_newlines = format!("  {encoded}\n");

    let decoded = decode_release_payload(with_newlines.as_bytes()).expect("decode plain base64");
    assert_eq!(decoded.name, "redis-cache");
    assert_eq!(decoded.version, 1);
    assert_eq!(decoded.chart.metadata.name, "redis");
}

#[test]
fn decode_release_payload_rejects_invalid_base64_and_corrupt_gzip() {
    let bad_b64 = decode_release_payload(b"!!!not-base64!!!");
    assert!(matches!(bad_b64, Err(HelmError::Decode(_))));

    let bad_gzip = BASE64_STANDARD.encode([0x1f_u8, 0x8b, 0x08, 0x00, 0xff, 0xff]);
    let res = decode_release_payload(bad_gzip.as_bytes());
    assert!(matches!(res, Err(HelmError::Decode(_))));

    let empty = decode_release_payload(b"   ");
    assert!(matches!(empty, Err(HelmError::Decode(_))));
}

#[test]
fn parse_release_name_and_revision_from_secret_name_fallback() {
    assert_eq!(
        parse_release_name_and_revision("sh.helm.release.v1.my-app.v12"),
        Some(("my-app".to_string(), 12))
    );
    assert_eq!(
        parse_release_name_and_revision("sh.helm.release.v1.my.dotted.release.v3"),
        Some(("my.dotted.release".to_string(), 3))
    );
    assert_eq!(parse_release_name_and_revision("unrelated-secret"), None);
    assert_eq!(
        parse_release_name_and_revision("sh.helm.release.v1.app.v0"),
        None
    );
}

#[test]
fn coalesce_values_deep_merges_nested_maps_and_preserves_defaults() {
    let defaults = json!({
        "replicaCount": 1,
        "image": {
            "repository": "nginx",
            "tag": "1.25",
            "pullPolicy": "IfNotPresent"
        }
    });
    let overrides = json!({
        "replicaCount": 3,
        "image": {
            "tag": "1.27"
        }
    });

    let merged = coalesce_values(&defaults, &overrides);
    assert_eq!(
        merged,
        json!({
            "replicaCount": 3,
            "image": {
                "repository": "nginx",
                "tag": "1.27",
                "pullPolicy": "IfNotPresent"
            }
        })
    );
}

#[test]
fn coalesce_values_removes_keys_set_to_null_in_overrides() {
    let defaults = json!({
        "service": { "type": "ClusterIP", "port": 80 },
        "metrics": { "enabled": true }
    });
    let overrides = json!({
        "metrics": null,
        "service": { "port": null }
    });

    let merged = coalesce_values(&defaults, &overrides);
    assert_eq!(merged, json!({ "service": { "type": "ClusterIP" } }));
}

#[test]
fn coalesce_values_replaces_arrays_wholesale() {
    let defaults = json!({ "args": ["--a", "--b"] });
    let overrides = json!({ "args": ["--c"] });

    let merged = coalesce_values(&defaults, &overrides);
    assert_eq!(merged, json!({ "args": ["--c"] }));
}

#[test]
fn coalesce_values_handles_empty_or_null_user_config() {
    let defaults = json!({ "replicaCount": 2 });
    assert_eq!(coalesce_values(&defaults, &json!(null)), defaults);
    assert_eq!(coalesce_values(&defaults, &json!({})), defaults);
}

#[test]
fn format_values_yaml_returns_empty_string_for_empty_object_and_valid_yaml_otherwise() {
    assert_eq!(format_values_yaml(&json!(null)), "");
    assert_eq!(format_values_yaml(&json!({})), "");

    let yaml = format_values_yaml(&json!({ "replicaCount": 3 }));
    assert!(yaml.contains("replicaCount: 3"));
}

fn make_storage_object(
    namespace: &str,
    name: &str,
    revision: i64,
    status: &str,
    chart_version: &str,
    driver: HelmStorageDriver,
) -> RawHelmStorageObject {
    let fixture = json!({
        "name": name,
        "namespace": namespace,
        "version": revision,
        "info": {
            "first_deployed": "2026-08-12T09:14:22Z",
            "last_deployed": "2026-12-28T11:52:08Z",
            "description": format!("Rev {revision} {status}"),
            "status": status,
            "notes": format!("Notes for {name} rev {revision}")
        },
        "chart": {
            "metadata": {
                "name": name,
                "version": chart_version,
                "appVersion": "1.2.3"
            },
            "values": {
                "replicaCount": 1,
                "metrics": { "enabled": false }
            }
        },
        "config": {
            "replicaCount": revision
        },
        "manifest": format!("---\n# rev {revision}\nkind: ConfigMap\n")
    });

    RawHelmStorageObject {
        object_name: format!("sh.helm.release.v1.{name}.v{revision}"),
        namespace: namespace.to_string(),
        release_name: name.to_string(),
        revision,
        driver,
        payload: encode_gzip_base64(&fixture),
    }
}

#[test]
fn summaries_group_multiple_revisions_and_pick_latest_with_revision_count() {
    let objects = vec![
        make_storage_object(
            "ingress",
            "ingress-nginx",
            1,
            "superseded",
            "4.10.0",
            HelmStorageDriver::Secret,
        ),
        make_storage_object(
            "ingress",
            "ingress-nginx",
            3,
            "deployed",
            "4.11.0",
            HelmStorageDriver::Secret,
        ),
        make_storage_object(
            "ingress",
            "ingress-nginx",
            2,
            "superseded",
            "4.10.1",
            HelmStorageDriver::Secret,
        ),
    ];

    let summaries = summaries_from_storage_objects(&objects);
    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0].name, "ingress-nginx");
    assert_eq!(summaries[0].revision, 3);
    assert_eq!(summaries[0].total_revisions, 3);
    assert_eq!(summaries[0].status, "deployed");
    assert_eq!(summaries[0].chart_display(), "ingress-nginx-4.11.0");
}

#[test]
fn summaries_skip_corrupt_secret_without_failing_valid_releases() {
    let mut corrupt = make_storage_object(
        "prod",
        "broken",
        1,
        "deployed",
        "1.0.0",
        HelmStorageDriver::Secret,
    );
    corrupt.payload = b"!!!corrupt-base64!!!".to_vec();

    let valid = make_storage_object(
        "prod",
        "healthy",
        2,
        "deployed",
        "2.0.0",
        HelmStorageDriver::Secret,
    );

    let summaries = summaries_from_storage_objects(&[corrupt, valid]);
    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0].name, "healthy");
}

#[test]
fn summaries_merge_secret_and_configmap_drivers_deterministically() {
    let objects = vec![
        make_storage_object(
            "z-ns",
            "zeta",
            1,
            "deployed",
            "1.0.0",
            HelmStorageDriver::ConfigMap,
        ),
        make_storage_object(
            "a-ns",
            "alpha",
            1,
            "failed",
            "1.0.0",
            HelmStorageDriver::Secret,
        ),
    ];

    let summaries = summaries_from_storage_objects(&objects);
    assert_eq!(summaries.len(), 2);
    assert_eq!(summaries[0].namespace, "a-ns");
    assert_eq!(summaries[0].driver, HelmStorageDriver::Secret);
    assert_eq!(summaries[1].namespace, "z-ns");
    assert_eq!(summaries[1].driver, HelmStorageDriver::ConfigMap);
}

#[test]
fn detail_selects_latest_by_default_and_specific_historical_revision_when_requested() {
    let objects = vec![
        make_storage_object(
            "ingress",
            "ingress-nginx",
            1,
            "superseded",
            "4.10.0",
            HelmStorageDriver::Secret,
        ),
        make_storage_object(
            "ingress",
            "ingress-nginx",
            2,
            "deployed",
            "4.11.0",
            HelmStorageDriver::Secret,
        ),
    ];

    let latest = detail_from_storage_objects("ingress", "ingress-nginx", &objects, None)
        .expect("latest detail");
    assert_eq!(latest.revision, 2);
    assert_eq!(latest.latest_revision, 2);
    assert_eq!(latest.revisions.len(), 2);
    assert_eq!(latest.revisions[0].revision, 2);
    assert!(latest.revisions[0].is_latest);
    assert_eq!(latest.revisions[1].revision, 1);
    assert!(!latest.revisions[1].is_latest);
    assert!(latest.user_values_yaml.contains("replicaCount: 2"));
    assert!(latest.computed_values_yaml.contains("enabled: false"));
    assert!(latest.manifest.contains("# rev 2"));

    let historical = detail_from_storage_objects("ingress", "ingress-nginx", &objects, Some(1))
        .expect("historical detail");
    assert_eq!(historical.revision, 1);
    assert_eq!(historical.latest_revision, 2);
    assert_eq!(historical.status, "superseded");
    assert!(historical.notes.contains("rev 1"));
    assert!(historical.manifest.contains("# rev 1"));
}

#[test]
fn detail_returns_not_found_for_missing_revision() {
    let objects = vec![make_storage_object(
        "ingress",
        "ingress-nginx",
        1,
        "deployed",
        "4.10.0",
        HelmStorageDriver::Secret,
    )];

    let err = detail_from_storage_objects("ingress", "ingress-nginx", &objects, Some(99))
        .expect_err("missing revision should fail");
    assert!(matches!(err, HelmError::NotFound(_)));
}

#[test]
fn classify_helm_error_detects_403_forbidden() {
    let forbidden = kube::Error::Api(kube::error::ErrorResponse {
        status: "Failure".to_string(),
        message: "secrets is forbidden".to_string(),
        reason: "Forbidden".to_string(),
        code: 403,
    });
    assert!(classify_helm_error(forbidden).is_forbidden());
}

#[test]
fn decompress_gzip_bounded_rejects_payload_exceeding_limit() {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(&vec![b'a'; 1024])
        .expect("write gzip payload");
    let compressed = encoder.finish().expect("finish gzip");

    let err = crate::helm::codec::decompress_gzip_bounded(&compressed, 128)
        .expect_err("payload over cap must fail");
    assert!(matches!(err, HelmError::Decode(_)));

    let ok = crate::helm::codec::decompress_gzip_bounded(&compressed, 1024)
        .expect("payload within cap must succeed");
    assert_eq!(ok.len(), 1024);
}

#[test]
fn combine_driver_objects_handles_partial_rbac_and_timeout_matrix() {
    use crate::helm::reader::combine_driver_objects;

    let secret_obj = make_storage_object(
        "prod",
        "app",
        1,
        "deployed",
        "1.0.0",
        HelmStorageDriver::Secret,
    );
    let cm_obj = make_storage_object(
        "prod",
        "cm-app",
        1,
        "deployed",
        "1.0.0",
        HelmStorageDriver::ConfigMap,
    );

    // Secret 403 + empty ConfigMaps => Forbidden
    let err = combine_driver_objects(Err(HelmError::Forbidden("403".into())), Ok(vec![]))
        .expect_err("403 with empty configmaps must return Forbidden");
    assert!(err.is_forbidden());

    // Secret 403 + non-empty ConfigMaps => Ok(configmaps)
    let ok = combine_driver_objects(
        Err(HelmError::Forbidden("403".into())),
        Ok(vec![cm_obj.clone()]),
    )
    .expect("403 with non-empty configmaps should fall back");
    assert_eq!(ok.len(), 1);

    // Secret Ok + ConfigMap 403 => Ok(secrets)
    let ok = combine_driver_objects(
        Ok(vec![secret_obj.clone()]),
        Err(HelmError::Forbidden("403".into())),
    )
    .expect("configmap 403 should be ignored when secret driver succeeds");
    assert_eq!(ok.len(), 1);

    // Secret Timeout + empty ConfigMaps => Timeout (never silently empty)
    let err = combine_driver_objects(Err(HelmError::Timeout("timed out".into())), Ok(vec![]))
        .expect_err("secret timeout with empty configmaps must propagate error");
    assert!(matches!(err, HelmError::Timeout(_)));

    // Empty Secrets + ConfigMap Timeout => Timeout (symmetric; never silently empty)
    let err = combine_driver_objects(Ok(vec![]), Err(HelmError::Timeout("cm timed out".into())))
        .expect_err("configmap timeout with empty secrets must propagate error");
    assert!(matches!(err, HelmError::Timeout(_)));

    // Empty Secrets + ConfigMap 403 => Ok(empty) (ConfigMap 403 still tolerated)
    let ok = combine_driver_objects(Ok(vec![]), Err(HelmError::Forbidden("403".into())))
        .expect("configmap 403 should be ignored when secret listing succeeded");
    assert!(ok.is_empty());
}

#[test]
fn storage_identity_overrides_divergent_inner_json_name_and_namespace() {
    let mut obj = make_storage_object(
        "inner-ns",
        "inner-name",
        1,
        "deployed",
        "1.0.0",
        HelmStorageDriver::Secret,
    );
    obj.namespace = "k8s-ns".to_string();
    obj.release_name = "k8s-release".to_string();

    let summaries = summaries_from_storage_objects(&[obj.clone()]);
    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0].namespace, "k8s-ns");
    assert_eq!(summaries[0].name, "k8s-release");

    let detail = detail_from_storage_objects("k8s-ns", "k8s-release", &[obj], None)
        .expect("detail should match storage identity");
    assert_eq!(detail.namespace, "k8s-ns");
    assert_eq!(detail.name, "k8s-release");
}

#[test]
fn duplicate_revisions_across_drivers_are_deduplicated_preferring_secret() {
    let secret_rev2 = make_storage_object(
        "prod",
        "api",
        2,
        "deployed",
        "2.0.0",
        HelmStorageDriver::Secret,
    );
    let cm_rev2 = make_storage_object(
        "prod",
        "api",
        2,
        "deployed",
        "2.0.0",
        HelmStorageDriver::ConfigMap,
    );
    let cm_rev1 = make_storage_object(
        "prod",
        "api",
        1,
        "superseded",
        "1.0.0",
        HelmStorageDriver::ConfigMap,
    );

    let objects = vec![cm_rev2, secret_rev2, cm_rev1];

    let summaries = summaries_from_storage_objects(&objects);
    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0].total_revisions, 2);
    assert_eq!(summaries[0].driver, HelmStorageDriver::Secret);

    let detail =
        detail_from_storage_objects("prod", "api", &objects, None).expect("deduped detail");
    assert_eq!(detail.revisions.len(), 2);
    assert_eq!(detail.revisions[0].revision, 2);
    assert_eq!(detail.revisions[0].driver, HelmStorageDriver::Secret);
    assert_eq!(detail.revisions[1].revision, 1);
    assert_eq!(detail.revisions[1].driver, HelmStorageDriver::ConfigMap);
}

#[test]
fn coalesce_values_prunes_null_keys_inside_newly_introduced_nested_maps() {
    let defaults = serde_json::json!({
        "replicaCount": 1
    });
    let overrides = serde_json::json!({
        "extra": {
            "drop": null,
            "keep": 42,
            "nested": {
                "alsoDrop": null,
                "ok": true
            }
        }
    });

    let merged = coalesce_values(&defaults, &overrides);
    assert_eq!(
        merged,
        serde_json::json!({
            "replicaCount": 1,
            "extra": {
                "keep": 42,
                "nested": {
                    "ok": true
                }
            }
        })
    );
}
