use std::collections::HashMap;
use std::time::Duration;

use serde_json::json;

use crate::mock_k8s::{MockK8sConfig, MockK8sServer};

#[tokio::test]
async fn list_nodes_issues_constant_3_concurrent_requests_for_2_and_150_nodes()
-> Result<(), Box<dyn std::error::Error>> {
    for count in [2, 150] {
        let server = MockK8sServer::start(MockK8sConfig {
            resource_count: count,
            delay: Duration::from_millis(80),
            ..Default::default()
        })
        .await?;
        let client = server.client()?;
        let nodes = orbit_core::kubernetes::nodes::list_nodes(&client).await?;

        assert_eq!(nodes.len(), count);
        assert_eq!(
            server.recorded_paths().len(),
            3,
            "list_nodes must issue exactly 3 HTTP requests for {count} nodes"
        );
        assert!(
            server.max_in_flight() >= 3,
            "list_nodes should run all 3 requests concurrently, peak in-flight was {}",
            server.max_in_flight()
        );
    }
    Ok(())
}

#[tokio::test]
async fn list_services_issues_constant_2_concurrent_requests_for_2_and_150_services()
-> Result<(), Box<dyn std::error::Error>> {
    for count in [2, 150] {
        let server = MockK8sServer::start(MockK8sConfig {
            resource_count: count,
            delay: Duration::from_millis(80),
            ..Default::default()
        })
        .await?;
        let client = server.client()?;
        let services = orbit_core::kubernetes::services::list_services(&client, None).await?;

        assert_eq!(services.len(), count);
        assert_eq!(
            server.recorded_paths().len(),
            2,
            "list_services must issue exactly 2 HTTP requests for {count} services"
        );
        assert!(
            server.max_in_flight() >= 2,
            "list_services should run both requests concurrently, peak in-flight was {}",
            server.max_in_flight()
        );
    }
    Ok(())
}

#[tokio::test]
async fn list_pods_issues_constant_2_requests_for_2_and_150_pods()
-> Result<(), Box<dyn std::error::Error>> {
    for count in [2, 150] {
        let server = MockK8sServer::start(MockK8sConfig {
            resource_count: count,
            ..Default::default()
        })
        .await?;
        let client = server.client()?;
        let pods = orbit_core::kubernetes::workloads::list_pods(&client, None).await?;

        assert_eq!(pods.len(), count);
        assert_eq!(
            server.recorded_paths().len(),
            2,
            "list_pods must issue exactly 2 HTTP requests for {count} pods"
        );
        assert!(pods.iter().all(|p| p.cpu.as_deref() == Some("50m")));
    }
    Ok(())
}

#[tokio::test]
async fn fetch_cluster_overview_issues_constant_4_requests_for_2_and_150_resources()
-> Result<(), Box<dyn std::error::Error>> {
    for count in [2, 150] {
        let server = MockK8sServer::start(MockK8sConfig {
            resource_count: count,
            ..Default::default()
        })
        .await?;
        let client = server.client()?;
        let summary = orbit_core::kubernetes::overview::fetch_cluster_overview(&client, None).await;

        assert_eq!(summary.nodes.total, count);
        assert_eq!(summary.pods.total, count);
        assert_eq!(summary.deployments.total, count);
        assert_eq!(summary.services.total, count);
        assert_eq!(
            server.recorded_paths().len(),
            4,
            "fetch_cluster_overview must issue exactly 4 HTTP requests for {count} resources"
        );
    }
    Ok(())
}

#[tokio::test]
async fn fetch_workloads_overview_issues_constant_8_requests_for_2_and_150_resources()
-> Result<(), Box<dyn std::error::Error>> {
    for count in [2, 150] {
        let server = MockK8sServer::start(MockK8sConfig {
            resource_count: count,
            ..Default::default()
        })
        .await?;
        let client = server.client()?;
        let snapshot =
            orbit_core::kubernetes::workloads_overview::fetch_workloads_overview(&client).await;

        assert_eq!(snapshot.pods.items.len(), count);
        assert_eq!(snapshot.deployments.items.len(), count);
        assert_eq!(snapshot.statefulsets.items.len(), count);
        assert_eq!(snapshot.daemonsets.items.len(), count);
        assert_eq!(snapshot.replicasets.items.len(), count);
        assert_eq!(snapshot.jobs.items.len(), count);
        assert_eq!(snapshot.cronjobs.items.len(), count);
        assert_eq!(snapshot.hpas.items.len(), count);
        assert_eq!(
            server.recorded_paths().len(),
            8,
            "fetch_workloads_overview must issue exactly 8 HTTP requests for {count} resources"
        );
    }
    Ok(())
}

#[tokio::test]
async fn get_resource_raw_policy_probes_concurrently_and_preserves_precedence()
-> Result<(), Box<dyn std::error::Error>> {
    // Only the 5th probe (MutatingWebhookConfiguration) exists: sequential takes >= 400ms, parallel < 200ms
    let mut routes = HashMap::new();
    routes.insert(
        "/apis/admissionregistration.k8s.io/v1/mutatingwebhookconfigurations/demo-policy"
            .to_string(),
        (
            200,
            json!({
                "apiVersion": "admissionregistration.k8s.io/v1",
                "kind": "MutatingWebhookConfiguration",
                "metadata": { "name": "demo-policy" }
            })
            .to_string(),
        ),
    );
    let server = MockK8sServer::start(MockK8sConfig {
        delay: Duration::from_millis(80),
        routes,
        ..Default::default()
    })
    .await?;
    let client = server.client()?;
    let val = orbit_core::kubernetes::raw::get_resource_raw(
        &client,
        Some("default"),
        "Policy",
        "demo-policy",
    )
    .await?;

    assert_eq!(
        val.get("kind").and_then(|v| v.as_str()),
        Some("MutatingWebhookConfiguration")
    );
    assert!(
        server.max_in_flight() >= 5,
        "Policy probes should run all 5 requests concurrently, peak in-flight was {}",
        server.max_in_flight()
    );

    // Precedence check: when both NetworkPolicy and ResourceQuota exist, NetworkPolicy wins
    let mut prec_routes = HashMap::new();
    prec_routes.insert(
        "/apis/networking.k8s.io/v1/namespaces/default/networkpolicies/shared-name".to_string(),
        (
            200,
            json!({
                "apiVersion": "networking.k8s.io/v1",
                "kind": "NetworkPolicy",
                "metadata": { "name": "shared-name", "namespace": "default" }
            })
            .to_string(),
        ),
    );
    prec_routes.insert(
        "/api/v1/namespaces/default/resourcequotas/shared-name".to_string(),
        (
            200,
            json!({
                "apiVersion": "v1",
                "kind": "ResourceQuota",
                "metadata": { "name": "shared-name", "namespace": "default" }
            })
            .to_string(),
        ),
    );
    let prec_server = MockK8sServer::start(MockK8sConfig {
        routes: prec_routes,
        ..Default::default()
    })
    .await?;
    let prec_val = orbit_core::kubernetes::raw::get_resource_raw(
        &prec_server.client()?,
        Some("default"),
        "Policy",
        "shared-name",
    )
    .await?;
    assert_eq!(
        prec_val.get("kind").and_then(|v| v.as_str()),
        Some("NetworkPolicy")
    );

    Ok(())
}
