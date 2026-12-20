use std::time::Duration;

use k8s_openapi::api::core::v1::Event;
use kube::{
    Client,
    api::{Api, ListParams},
};

use crate::kubernetes::models::EventInfo;
use crate::kubernetes::namespaces::format_age;

pub const EVENT_FETCH_TIMEOUT: Duration = Duration::from_secs(10);

/// Extracts a Unix timestamp (seconds) for sorting events newest-first.
pub fn event_sort_timestamp(e: &Event) -> Option<i64> {
    e.last_timestamp
        .as_ref()
        .map(|t| t.0.timestamp())
        .or_else(|| e.event_time.as_ref().map(|t| t.0.timestamp()))
        .or_else(|| e.first_timestamp.as_ref().map(|t| t.0.timestamp()))
        .or_else(|| {
            e.metadata
                .creation_timestamp
                .as_ref()
                .map(|t| t.0.timestamp())
        })
}

/// Builds a Kubernetes field selector targeting a single involved object name.
pub fn build_event_field_selector(object_name: Option<&str>) -> Option<String> {
    object_name
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(|name| format!("involvedObject.name={name}"))
}

/// Formats and sorts Kubernetes `Event` objects newest-first.
pub fn sort_events_newest_first(events: Vec<Event>) -> Vec<EventInfo> {
    let mut keyed: Vec<(Option<i64>, EventInfo)> = events
        .iter()
        .map(|e| (event_sort_timestamp(e), format_event(e)))
        .collect();
    keyed.sort_by_key(|item| std::cmp::Reverse(item.0));
    keyed.into_iter().map(|(_, info)| info).collect()
}

/// Formats a Kubernetes `Event` into `EventInfo`.
pub fn format_event(e: &Event) -> EventInfo {
    let uid = e.metadata.uid.clone().unwrap_or_default();
    let name = e.metadata.name.clone().unwrap_or_default();

    // Determine the most representative timestamp for age/time
    let last_seen_time = e
        .last_timestamp
        .clone()
        .or_else(|| {
            e.event_time
                .as_ref()
                .map(|t| k8s_openapi::apimachinery::pkg::apis::meta::v1::Time(t.0))
        })
        .or_else(|| e.first_timestamp.clone())
        .or_else(|| e.metadata.creation_timestamp.clone());

    let time = format_age(&last_seen_time);

    let r#type = e.type_.clone().unwrap_or_else(|| "Normal".to_string());
    let reason = e.reason.clone().unwrap_or_default();

    let object_name = e.involved_object.name.clone().unwrap_or_default();
    let object_kind = e.involved_object.kind.clone().unwrap_or_default();
    let message = e.message.clone().unwrap_or_default();
    let namespace = e.metadata.namespace.clone().unwrap_or_default();

    let source = e
        .source
        .as_ref()
        .and_then(|s| s.component.clone())
        .or_else(|| e.reporting_component.clone())
        .unwrap_or_else(|| "Unknown".to_string());

    let first_seen = e
        .first_timestamp
        .as_ref()
        .map(|t| t.0.format("%b %d, %Y, %I:%M %p").to_string())
        .unwrap_or_default();

    let last_seen = e
        .last_timestamp
        .as_ref()
        .map(|t| t.0.format("%b %d, %Y, %I:%M %p").to_string())
        .or_else(|| {
            e.event_time
                .as_ref()
                .map(|t| t.0.format("%b %d, %Y, %I:%M %p").to_string())
        })
        .unwrap_or_default();

    let count = e
        .count
        .or_else(|| e.series.as_ref().and_then(|s| s.count))
        .unwrap_or(1);

    let labels = e.metadata.labels.clone().unwrap_or_default();
    let annotations = e.metadata.annotations.clone().unwrap_or_default();

    EventInfo {
        uid,
        name,
        time,
        r#type,
        reason,
        object_name,
        object_kind,
        message,
        namespace,
        source,
        first_seen,
        last_seen,
        count,
        labels,
        annotations,
    }
}

/// Lists all Events in the specified namespace or all namespaces.
pub async fn list_events(
    client: &Client,
    namespace: Option<String>,
) -> Result<Vec<EventInfo>, kube::Error> {
    let api: Api<Event> = if let Some(ns) = namespace {
        Api::namespaced(client.clone(), &ns)
    } else {
        Api::all(client.clone())
    };

    let mut list = Vec::new();
    for e in api.list(&ListParams::default()).await? {
        list.push(format_event(&e));
    }

    Ok(list)
}

/// Lists Events scoped for a resource drawer.
///
/// Namespaced resources query the full namespace without an `involvedObject.name` filter
/// so workloads retain child ReplicaSet/Pod events. Cluster-scoped resources query across
/// all namespaces with an optional `involvedObject.name` field selector, falling back to
/// the `default` namespace if cluster-wide listing returns 403 Forbidden.
pub async fn list_resource_events(
    client: &Client,
    namespace: Option<&str>,
    object_name: Option<&str>,
) -> Result<Vec<EventInfo>, kube::Error> {
    let events = if let Some(ns) = namespace.map(str::trim).filter(|ns| !ns.is_empty()) {
        Api::<Event>::namespaced(client.clone(), ns)
            .list(&ListParams::default())
            .await?
            .items
    } else {
        let mut params = ListParams::default();
        if let Some(selector) = build_event_field_selector(object_name) {
            params = params.fields(&selector);
        }
        match Api::<Event>::all(client.clone()).list(&params).await {
            Ok(list) => list.items,
            Err(kube::Error::Api(ref err)) if err.code == 403 => {
                Api::<Event>::namespaced(client.clone(), "default")
                    .list(&params)
                    .await?
                    .items
            }
            Err(err) => return Err(err),
        }
    };

    Ok(sort_events_newest_first(events))
}

/// Fetches Events with a timeout and human-readable error string.
pub async fn fetch_events(
    client: &Client,
    namespace: Option<String>,
) -> Result<Vec<EventInfo>, String> {
    match tokio::time::timeout(EVENT_FETCH_TIMEOUT, list_events(client, namespace)).await {
        Ok(Ok(list)) => Ok(list),
        Ok(Err(kube::Error::Api(api_err))) => Err(api_err.message),
        Ok(Err(err)) => Err(err.to_string()),
        Err(_) => Err("Timed out fetching events after 10s".to_string()),
    }
}

/// Fetches drawer-scoped Events with a timeout and human-readable error string.
pub async fn fetch_resource_events(
    client: &Client,
    namespace: Option<&str>,
    object_name: Option<&str>,
) -> Result<Vec<EventInfo>, String> {
    match tokio::time::timeout(
        EVENT_FETCH_TIMEOUT,
        list_resource_events(client, namespace, object_name),
    )
    .await
    {
        Ok(Ok(list)) => Ok(list),
        Ok(Err(kube::Error::Api(api_err))) => Err(api_err.message),
        Ok(Err(err)) => Err(err.to_string()),
        Err(_) => Err("Timed out fetching events after 10s".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};
    use k8s_openapi::api::core::v1::{EventSource, ObjectReference};
    use k8s_openapi::apimachinery::pkg::apis::meta::v1::{ObjectMeta, Time};
    use std::collections::BTreeMap;

    #[test]
    fn test_format_event_basic() {
        let first_seen_time = Utc.with_ymd_and_hms(2026, 7, 12, 10, 0, 0).unwrap();
        let last_seen_time = Utc.with_ymd_and_hms(2026, 7, 12, 10, 5, 0).unwrap();

        let mut labels = BTreeMap::new();
        labels.insert("app".to_string(), "orbit-event".to_string());

        let event = Event {
            metadata: ObjectMeta {
                uid: Some("event-uid-123".to_string()),
                name: Some("pod-scheduled.12345".to_string()),
                namespace: Some("test-namespace".to_string()),
                creation_timestamp: Some(Time(first_seen_time)),
                labels: Some(labels),
                ..Default::default()
            },
            involved_object: ObjectReference {
                kind: Some("Pod".to_string()),
                name: Some("test-pod".to_string()),
                ..Default::default()
            },
            reason: Some("Scheduled".to_string()),
            message: Some("Successfully assigned test-namespace/test-pod to node".to_string()),
            type_: Some("Normal".to_string()),
            first_timestamp: Some(Time(first_seen_time)),
            last_timestamp: Some(Time(last_seen_time)),
            count: Some(5),
            source: Some(EventSource {
                component: Some("default-scheduler".to_string()),
                ..Default::default()
            }),
            ..Default::default()
        };

        let info = format_event(&event);

        assert_eq!(info.uid, "event-uid-123");
        assert_eq!(info.name, "pod-scheduled.12345");
        assert_eq!(info.r#type, "Normal");
        assert_eq!(info.reason, "Scheduled");
        assert_eq!(info.object_name, "test-pod");
        assert_eq!(info.object_kind, "Pod");
        assert_eq!(
            info.message,
            "Successfully assigned test-namespace/test-pod to node"
        );
        assert_eq!(info.namespace, "test-namespace");
        assert_eq!(info.source, "default-scheduler");
        assert_eq!(info.count, 5);
        assert!(!info.first_seen.is_empty());
        assert!(!info.last_seen.is_empty());
        assert_eq!(
            info.labels.get("app").map(|s| s.as_str()),
            Some("orbit-event")
        );
    }

    #[test]
    fn test_format_event_defaults_when_optional_fields_missing() {
        let creation_time = Utc.with_ymd_and_hms(2026, 7, 12, 10, 0, 0).unwrap();

        let event = Event {
            metadata: ObjectMeta {
                uid: Some("event-uid-defaults".to_string()),
                creation_timestamp: Some(Time(creation_time)),
                ..Default::default()
            },
            ..Default::default()
        };

        let info = format_event(&event);

        assert_eq!(info.uid, "event-uid-defaults");
        assert_eq!(info.r#type, "Normal");
        assert_eq!(info.source, "Unknown");
        assert_eq!(info.count, 1);
        assert_eq!(info.first_seen, "");
        assert_eq!(info.last_seen, "");
        assert_ne!(info.time, "Unknown");
    }

    #[test]
    fn test_format_event_falls_back_to_event_time_reporting_component_and_series_count() {
        use k8s_openapi::api::core::v1::EventSeries;
        use k8s_openapi::apimachinery::pkg::apis::meta::v1::MicroTime;

        let event_time = Utc.with_ymd_and_hms(2026, 7, 12, 12, 0, 0).unwrap();
        let event = Event {
            metadata: ObjectMeta {
                uid: Some("event-uid-modern".to_string()),
                name: Some("modern-event".to_string()),
                namespace: Some("default".to_string()),
                ..Default::default()
            },
            first_timestamp: None,
            last_timestamp: None,
            event_time: Some(MicroTime(event_time)),
            source: None,
            reporting_component: Some("kubelet".to_string()),
            count: None,
            series: Some(EventSeries {
                count: Some(7),
                last_observed_time: Some(MicroTime(event_time)),
            }),
            ..Default::default()
        };

        let info = format_event(&event);
        assert_eq!(info.source, "kubelet");
        assert_eq!(info.count, 7);
        assert_ne!(info.time, "Unknown");
        assert!(!info.time.is_empty());
        assert!(!info.last_seen.is_empty());
    }

    #[test]
    fn test_build_event_field_selector() {
        assert_eq!(
            build_event_field_selector(Some("my-node")),
            Some("involvedObject.name=my-node".to_string())
        );
        assert_eq!(build_event_field_selector(Some("  ")), None);
        assert_eq!(build_event_field_selector(None), None);
    }

    #[test]
    fn test_sort_events_newest_first() {
        use k8s_openapi::apimachinery::pkg::apis::meta::v1::MicroTime;

        let t1 = Utc.with_ymd_and_hms(2026, 7, 12, 10, 0, 0).unwrap();
        let t2 = Utc.with_ymd_and_hms(2026, 7, 12, 11, 0, 0).unwrap();
        let t3 = Utc.with_ymd_and_hms(2026, 7, 12, 12, 0, 0).unwrap();

        let events = vec![
            Event {
                metadata: ObjectMeta {
                    uid: Some("oldest".to_string()),
                    creation_timestamp: Some(Time(t1)),
                    ..Default::default()
                },
                ..Default::default()
            },
            Event {
                metadata: ObjectMeta {
                    uid: Some("newest".to_string()),
                    ..Default::default()
                },
                last_timestamp: Some(Time(t3)),
                ..Default::default()
            },
            Event {
                metadata: ObjectMeta {
                    uid: Some("middle".to_string()),
                    ..Default::default()
                },
                event_time: Some(MicroTime(t2)),
                ..Default::default()
            },
        ];

        let sorted = sort_events_newest_first(events);
        let uids: Vec<&str> = sorted.iter().map(|e| e.uid.as_str()).collect();
        assert_eq!(uids, vec!["newest", "middle", "oldest"]);
    }
}
