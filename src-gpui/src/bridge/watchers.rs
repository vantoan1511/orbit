use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use k8s_openapi::api::admissionregistration::v1::{
    MutatingWebhookConfiguration, ValidatingWebhookConfiguration,
};
use k8s_openapi::api::apps::v1::{DaemonSet, Deployment, ReplicaSet, StatefulSet};
use k8s_openapi::api::autoscaling::v2::HorizontalPodAutoscaler;
use k8s_openapi::api::batch::v1::{CronJob, Job};
use k8s_openapi::api::core::v1::{
    ConfigMap, Endpoints, Event, LimitRange, Namespace, Node, PersistentVolume,
    PersistentVolumeClaim, Pod, ResourceQuota, Secret, Service, ServiceAccount,
};
use k8s_openapi::api::networking::v1::{Ingress, NetworkPolicy};
use k8s_openapi::api::rbac::v1::{ClusterRole, ClusterRoleBinding, Role, RoleBinding};
use k8s_openapi::api::storage::v1::StorageClass;
use orbit_core::kubernetes::batch::{map_cronjob, map_job};
use orbit_core::kubernetes::configmaps::format_configmap;
use orbit_core::kubernetes::events::format_event;
use orbit_core::kubernetes::hpa::map_hpa;
use orbit_core::kubernetes::ingresses::map_ingress;
use orbit_core::kubernetes::metrics::poll_pod_metrics_typed;
use orbit_core::kubernetes::models::PolicyInfo;
use orbit_core::kubernetes::namespaces::map_namespace;
use orbit_core::kubernetes::nodes::map_node;
use orbit_core::kubernetes::policies::{
    format_limit_range, format_mut_webhook, format_network_policy, format_pod_security_namespace,
    format_resource_quota, format_val_webhook,
};
use orbit_core::kubernetes::rbac::{
    map_cluster_role, map_cluster_role_binding, map_role, map_role_binding, map_service_account,
};
use orbit_core::kubernetes::secrets::format_secret;
use orbit_core::kubernetes::services::{extract_endpoints_summary, map_service};
use orbit_core::kubernetes::storage::{format_pv, format_pvc, format_storage_class};
use orbit_core::kubernetes::watch_health::{
    WATCHER_GIVE_UP_AFTER, WatcherConnectionState, WatcherHealthTracker,
};
use orbit_core::kubernetes::watchers::{
    TypedWatcherContext, WatchAction, WatchItem, WatchUpdate, watch_resource_typed,
    watch_resource_typed_filtered,
};
use orbit_core::kubernetes::workloads::{
    map_daemonset, map_deployment, map_pod, map_replicaset, map_statefulset,
};
use tokio::sync::{mpsc, watch};

use super::*;
use crate::state::{ClusterBridgeEvent, ResourceWatchPayload, WatchResourceKind};

pub struct ActiveResourceWatcher {
    cancel_tx: watch::Sender<bool>,
    abort_handles: Vec<tokio::task::AbortHandle>,
    watcher_ids: Vec<String>,
}

impl ActiveResourceWatcher {
    pub fn new(
        cancel_tx: watch::Sender<bool>,
        abort_handles: Vec<tokio::task::AbortHandle>,
    ) -> Self {
        Self {
            cancel_tx,
            abort_handles,
            watcher_ids: Vec::new(),
        }
    }

    pub fn with_watcher_ids(mut self, watcher_ids: Vec<String>) -> Self {
        self.watcher_ids = watcher_ids;
        self
    }

    fn stop_and_unregister(self, health_tracker: Option<&WatcherHealthTracker>) {
        let _ = self.cancel_tx.send(true);
        for handle in self.abort_handles {
            handle.abort();
        }
        if let Some(tracker) = health_tracker {
            let now = Instant::now();
            for watcher_id in &self.watcher_ids {
                tracker.unregister(watcher_id, now);
            }
        }
    }
}

#[derive(Default)]
struct ClusterWatcherSession {
    generation: u64,
    watchers: HashMap<WatchResourceKind, ActiveResourceWatcher>,
    health_tracker: Option<Arc<WatcherHealthTracker>>,
    cluster_cancel_tx: Option<watch::Sender<bool>>,
    watch_tx: Option<mpsc::Sender<ResourceWatchPayload>>,
    forwarder_handle: Option<tokio::task::AbortHandle>,
    give_up_handle: Option<tokio::task::AbortHandle>,
}

impl ClusterWatcherSession {
    fn is_terminated(&self) -> bool {
        self.health_tracker
            .as_ref()
            .is_some_and(|t| t.state() == WatcherConnectionState::Suspended)
            || self
                .cluster_cancel_tx
                .as_ref()
                .is_some_and(|tx| *tx.borrow())
            || self.watch_tx.as_ref().is_some_and(mpsc::Sender::is_closed)
    }

    fn stop_all(&mut self) {
        let tracker = self.health_tracker.as_deref();
        for (_, active) in self.watchers.drain() {
            active.stop_and_unregister(tracker);
        }
        if let Some(tx) = self.cluster_cancel_tx.take() {
            let _ = tx.send(true);
        }
        if let Some(handle) = self.forwarder_handle.take() {
            handle.abort();
        }
        if let Some(handle) = self.give_up_handle.take() {
            handle.abort();
        }
        self.health_tracker = None;
        self.watch_tx = None;
        self.generation = 0;
    }
}

#[derive(Default)]
pub struct ResourceWatcherRegistry {
    sessions: HashMap<String, ClusterWatcherSession>,
}

impl ResourceWatcherRegistry {
    pub fn sync<F>(
        &mut self,
        cluster_id: &str,
        generation: u64,
        desired: &[WatchResourceKind],
        mut spawn_kind: F,
    ) where
        F: FnMut(WatchResourceKind) -> ActiveResourceWatcher,
    {
        let session = self.sessions.entry(cluster_id.to_string()).or_default();
        if session.generation != generation || session.is_terminated() {
            session.stop_all();
            session.generation = generation;
        }

        let desired_set: HashSet<WatchResourceKind> = desired.iter().copied().collect();
        let to_remove: Vec<WatchResourceKind> = session
            .watchers
            .keys()
            .copied()
            .filter(|kind| !desired_set.contains(kind))
            .collect();
        for kind in to_remove {
            if let Some(active) = session.watchers.remove(&kind) {
                active.stop_and_unregister(session.health_tracker.as_deref());
            }
        }

        for &kind in desired {
            session
                .watchers
                .entry(kind)
                .or_insert_with(|| spawn_kind(kind));
        }
    }

    pub(super) fn ensure_cluster_session(
        &mut self,
        cluster_id: &str,
        generation: u64,
        event_tx: &mpsc::UnboundedSender<ClusterBridgeEvent>,
    ) -> (
        Arc<WatcherHealthTracker>,
        mpsc::Sender<ResourceWatchPayload>,
        watch::Receiver<bool>,
    ) {
        let session = self.sessions.entry(cluster_id.to_string()).or_default();
        if session.generation != generation || session.is_terminated() {
            session.stop_all();
            session.generation = generation;
        }

        if let (Some(tracker), Some(tx), Some(cancel_tx)) = (
            &session.health_tracker,
            &session.watch_tx,
            &session.cluster_cancel_tx,
        ) {
            return (tracker.clone(), tx.clone(), cancel_tx.subscribe());
        }

        let (watch_tx, watch_rx) =
            mpsc::channel::<ResourceWatchPayload>(WATCH_CHANNEL_CAPACITY);
        let (cluster_cancel_tx, cluster_cancel_rx) = watch::channel(false);
        let health_tracker =
            WatcherHealthTracker::new(WATCHER_GIVE_UP_AFTER, cluster_cancel_tx.clone());

        let fwd_event_tx = event_tx.clone();
        let fwd_cluster = cluster_id.to_string();
        let forwarder_handle = tokio::spawn(forward_watch_payloads(
            fwd_cluster,
            generation,
            watch_rx,
            fwd_event_tx,
            cluster_cancel_rx,
            WATCH_BRIDGE_COALESCE_INTERVAL,
        ))
        .abort_handle();

        let give_up_tracker = health_tracker.clone();
        let mut give_up_cancel = cluster_cancel_tx.subscribe();
        let give_up_handle = tokio::spawn(async move {
            let mut ticker = tokio::time::interval(WATCHER_GIVE_UP_CHECK_INTERVAL);
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    res = give_up_cancel.changed() => {
                        if res.is_err() || *give_up_cancel.borrow() {
                            break;
                        }
                    }
                    _ = ticker.tick() => {
                        if give_up_tracker.check_give_up(Instant::now()).is_some() {
                            break;
                        }
                    }
                }
            }
        })
        .abort_handle();

        let watcher_cancel_rx = cluster_cancel_tx.subscribe();
        session.health_tracker = Some(health_tracker.clone());
        session.cluster_cancel_tx = Some(cluster_cancel_tx);
        session.watch_tx = Some(watch_tx.clone());
        session.forwarder_handle = Some(forwarder_handle);
        session.give_up_handle = Some(give_up_handle);
        (health_tracker, watch_tx, watcher_cancel_rx)
    }

    pub fn stop_cluster(&mut self, cluster_id: &str) {
        if let Some(mut session) = self.sessions.remove(cluster_id) {
            session.stop_all();
        }
    }

    pub fn stop_all(&mut self) {
        for (_, mut session) in self.sessions.drain() {
            session.stop_all();
        }
    }

    #[cfg(test)]
    pub fn active_count(&self) -> usize {
        self.sessions.values().map(|s| s.watchers.len()).sum()
    }

    #[cfg(test)]
    pub fn active_count_for_cluster(&self, cluster_id: &str) -> usize {
        self.sessions
            .get(cluster_id)
            .map_or(0, |s| s.watchers.len())
    }

    #[cfg(test)]
    pub fn is_active(&self, kind: WatchResourceKind) -> bool {
        self.sessions
            .values()
            .any(|s| s.watchers.contains_key(&kind))
    }

    #[cfg(test)]
    pub fn is_active_for_cluster(&self, cluster_id: &str, kind: WatchResourceKind) -> bool {
        self.sessions
            .get(cluster_id)
            .is_some_and(|s| s.watchers.contains_key(&kind))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum WatchPayloadSlot {
    Namespaces,
    Deployments,
    StatefulSets,
    DaemonSets,
    ReplicaSets,
    Jobs,
    CronJobs,
    Pods,
    PodMetrics,
    Services,
    ServiceEndpoints,
    Ingresses,
    ConfigMaps,
    Secrets,
    PersistentVolumes,
    PersistentVolumeClaims,
    StorageClasses,
    Hpas,
    NetworkPolicies,
    PodSecurity,
    ResourceQuotas(&'static str),
    AdmissionWebhooks(&'static str),
    ServiceAccounts,
    Roles,
    RoleBindings,
    ClusterRoles,
    ClusterRoleBindings,
    SecurityOverview(&'static str),
    Nodes,
    Events,
}

impl WatchPayloadSlot {
    fn from_payload(payload: &ResourceWatchPayload) -> Self {
        match payload {
            ResourceWatchPayload::Namespaces(_) => Self::Namespaces,
            ResourceWatchPayload::Deployments(_) => Self::Deployments,
            ResourceWatchPayload::StatefulSets(_) => Self::StatefulSets,
            ResourceWatchPayload::DaemonSets(_) => Self::DaemonSets,
            ResourceWatchPayload::ReplicaSets(_) => Self::ReplicaSets,
            ResourceWatchPayload::Jobs(_) => Self::Jobs,
            ResourceWatchPayload::CronJobs(_) => Self::CronJobs,
            ResourceWatchPayload::Pods(_) => Self::Pods,
            ResourceWatchPayload::PodMetrics(_) => Self::PodMetrics,
            ResourceWatchPayload::Services(_) => Self::Services,
            ResourceWatchPayload::ServiceEndpoints(_) => Self::ServiceEndpoints,
            ResourceWatchPayload::Ingresses(_) => Self::Ingresses,
            ResourceWatchPayload::ConfigMaps(_) => Self::ConfigMaps,
            ResourceWatchPayload::Secrets(_) => Self::Secrets,
            ResourceWatchPayload::PersistentVolumes(_) => Self::PersistentVolumes,
            ResourceWatchPayload::PersistentVolumeClaims(_) => Self::PersistentVolumeClaims,
            ResourceWatchPayload::StorageClasses(_) => Self::StorageClasses,
            ResourceWatchPayload::Hpas(_) => Self::Hpas,
            ResourceWatchPayload::NetworkPolicies(_) => Self::NetworkPolicies,
            ResourceWatchPayload::PodSecurity(_) => Self::PodSecurity,
            ResourceWatchPayload::ResourceQuotas { prefix, .. } => Self::ResourceQuotas(prefix),
            ResourceWatchPayload::AdmissionWebhooks { prefix, .. } => {
                Self::AdmissionWebhooks(prefix)
            }
            ResourceWatchPayload::ServiceAccounts(_) => Self::ServiceAccounts,
            ResourceWatchPayload::Roles(_) => Self::Roles,
            ResourceWatchPayload::RoleBindings(_) => Self::RoleBindings,
            ResourceWatchPayload::ClusterRoles(_) => Self::ClusterRoles,
            ResourceWatchPayload::ClusterRoleBindings(_) => Self::ClusterRoleBindings,
            ResourceWatchPayload::SecurityOverview { prefix, .. } => Self::SecurityOverview(prefix),
            ResourceWatchPayload::Nodes(_) => Self::Nodes,
            ResourceWatchPayload::Events(_) => Self::Events,
        }
    }
}

fn merge_watch_update<T>(existing: &mut WatchUpdate<T>, incoming: WatchUpdate<T>) {
    match (existing, incoming) {
        (target, WatchUpdate::Reset(snapshot)) => {
            *target = WatchUpdate::Reset(snapshot);
        }
        (WatchUpdate::Reset(snapshot), WatchUpdate::Delta(deltas)) => {
            let mut indices: HashMap<String, usize> = snapshot
                .iter()
                .enumerate()
                .map(|(idx, (key, _))| (key.clone(), idx))
                .collect();
            let mut slots: Vec<Option<(String, T)>> = snapshot.drain(..).map(Some).collect();
            for item in deltas {
                match item.action {
                    WatchAction::Applied => {
                        if let Some(&idx) = indices.get(&item.key) {
                            slots[idx] = Some((item.key, item.item));
                        } else {
                            indices.insert(item.key.clone(), slots.len());
                            slots.push(Some((item.key, item.item)));
                        }
                    }
                    WatchAction::Deleted => {
                        if let Some(idx) = indices.remove(&item.key) {
                            slots[idx] = None;
                        }
                    }
                }
            }
            *snapshot = slots.into_iter().flatten().collect();
        }
        (WatchUpdate::Delta(existing_deltas), WatchUpdate::Delta(incoming_deltas)) => {
            let mut indices: HashMap<String, usize> = existing_deltas
                .iter()
                .enumerate()
                .map(|(idx, item)| (item.key.clone(), idx))
                .collect();
            for item in incoming_deltas {
                coalesce_delta_item(existing_deltas, &mut indices, item);
            }
        }
    }
}

fn coalesce_delta_item<T>(
    deltas: &mut Vec<WatchItem<T>>,
    indices: &mut HashMap<String, usize>,
    item: WatchItem<T>,
) {
    if let Some(&idx) = indices.get(&item.key) {
        deltas[idx] = item;
    } else {
        indices.insert(item.key.clone(), deltas.len());
        deltas.push(item);
    }
}

fn merge_watch_payload(existing: &mut ResourceWatchPayload, incoming: ResourceWatchPayload) {
    use ResourceWatchPayload as P;
    match (existing, incoming) {
        (P::Namespaces(a), P::Namespaces(b)) => merge_watch_update(a, b),
        (P::Deployments(a), P::Deployments(b)) => merge_watch_update(a, b),
        (P::StatefulSets(a), P::StatefulSets(b)) => merge_watch_update(a, b),
        (P::DaemonSets(a), P::DaemonSets(b)) => merge_watch_update(a, b),
        (P::ReplicaSets(a), P::ReplicaSets(b)) => merge_watch_update(a, b),
        (P::Jobs(a), P::Jobs(b)) => merge_watch_update(a, b),
        (P::CronJobs(a), P::CronJobs(b)) => merge_watch_update(a, b),
        (P::Pods(a), P::Pods(b)) => merge_watch_update(a, b),
        (P::PodMetrics(a), P::PodMetrics(b)) => *a = b,
        (P::Services(a), P::Services(b)) => merge_watch_update(a, b),
        (P::ServiceEndpoints(a), P::ServiceEndpoints(b)) => merge_watch_update(a, b),
        (P::Ingresses(a), P::Ingresses(b)) => merge_watch_update(a, b),
        (P::ConfigMaps(a), P::ConfigMaps(b)) => merge_watch_update(a, b),
        (P::Secrets(a), P::Secrets(b)) => merge_watch_update(a, b),
        (P::PersistentVolumes(a), P::PersistentVolumes(b)) => merge_watch_update(a, b),
        (P::PersistentVolumeClaims(a), P::PersistentVolumeClaims(b)) => merge_watch_update(a, b),
        (P::StorageClasses(a), P::StorageClasses(b)) => merge_watch_update(a, b),
        (P::Hpas(a), P::Hpas(b)) => merge_watch_update(a, b),
        (P::NetworkPolicies(a), P::NetworkPolicies(b)) => merge_watch_update(a, b),
        (P::PodSecurity(a), P::PodSecurity(b)) => merge_watch_update(a, b),
        (P::ResourceQuotas { update: a, .. }, P::ResourceQuotas { update: b, .. }) => {
            merge_watch_update(a, b);
        }
        (P::AdmissionWebhooks { update: a, .. }, P::AdmissionWebhooks { update: b, .. }) => {
            merge_watch_update(a, b);
        }
        (P::ServiceAccounts(a), P::ServiceAccounts(b)) => merge_watch_update(a, b),
        (P::Roles(a), P::Roles(b)) => merge_watch_update(a, b),
        (P::RoleBindings(a), P::RoleBindings(b)) => merge_watch_update(a, b),
        (P::ClusterRoles(a), P::ClusterRoles(b)) => merge_watch_update(a, b),
        (P::ClusterRoleBindings(a), P::ClusterRoleBindings(b)) => merge_watch_update(a, b),
        (P::SecurityOverview { update: a, .. }, P::SecurityOverview { update: b, .. }) => {
            merge_watch_update(a, b);
        }
        (P::Nodes(a), P::Nodes(b)) => merge_watch_update(a, b),
        (P::Events(a), P::Events(b)) => merge_watch_update(a, b),
        (target, other) => *target = other,
    }
}

#[derive(Default)]
struct WatchPayloadCoalescer {
    entries: Vec<(WatchPayloadSlot, ResourceWatchPayload)>,
    indices: HashMap<WatchPayloadSlot, usize>,
}

impl WatchPayloadCoalescer {
    fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn push(&mut self, payload: ResourceWatchPayload) {
        let slot = WatchPayloadSlot::from_payload(&payload);
        if let Some(&idx) = self.indices.get(&slot) {
            merge_watch_payload(&mut self.entries[idx].1, payload);
        } else {
            self.indices.insert(slot, self.entries.len());
            self.entries.push((slot, payload));
        }
    }

    fn flush_into(
        &mut self,
        cluster_id: &str,
        generation: u64,
        event_tx: &mpsc::UnboundedSender<ClusterBridgeEvent>,
    ) -> bool {
        if self.entries.is_empty() {
            return true;
        }
        self.indices.clear();
        for (_, payload) in self.entries.drain(..) {
            if event_tx
                .send(ClusterBridgeEvent::ResourceWatchUpdated {
                    cluster_id: cluster_id.to_string(),
                    generation,
                    payload,
                })
                .is_err()
            {
                return false;
            }
        }
        true
    }
}

pub async fn forward_watch_payloads(
    cluster_id: String,
    generation: u64,
    mut watch_rx: mpsc::Receiver<ResourceWatchPayload>,
    event_tx: mpsc::UnboundedSender<ClusterBridgeEvent>,
    mut cancel_rx: watch::Receiver<bool>,
    coalesce_interval: Duration,
) {
    if *cancel_rx.borrow() {
        return;
    }

    let mut coalescer = WatchPayloadCoalescer::default();
    let mut flush_tick = tokio::time::interval_at(
        tokio::time::Instant::now() + coalesce_interval,
        coalesce_interval,
    );
    flush_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            biased;
            res = cancel_rx.changed() => {
                if res.is_err() || *cancel_rx.borrow() {
                    return;
                }
            }
            _ = flush_tick.tick(), if !coalescer.is_empty() => {
                if !coalescer.flush_into(&cluster_id, generation, &event_tx) {
                    return;
                }
            }
            maybe_payload = watch_rx.recv() => {
                let Some(payload) = maybe_payload else {
                    break;
                };
                coalescer.push(payload);
            }
        }
    }

    let _ = coalescer.flush_into(&cluster_id, generation, &event_tx);
}

pub(super) fn spawn_cancel_relay(
    mut cluster_cancel_rx: watch::Receiver<bool>,
    kind_cancel_tx: watch::Sender<bool>,
) -> tokio::task::AbortHandle {
    tokio::spawn(async move {
        if *cluster_cancel_rx.borrow() {
            let _ = kind_cancel_tx.send(true);
            return;
        }
        loop {
            tokio::select! {
                _ = kind_cancel_tx.closed() => break,
                res = cluster_cancel_rx.changed() => {
                    if res.is_err() || *cluster_cancel_rx.borrow() {
                        let _ = kind_cancel_tx.send(true);
                        break;
                    }
                }
            }
        }
    })
    .abort_handle()
}

pub(super) fn spawn_resource_watcher(
    kind: WatchResourceKind,
    client: kube::Client,
    health_tracker: Arc<WatcherHealthTracker>,
    watch_tx: mpsc::Sender<ResourceWatchPayload>,
    cluster_cancel_rx: watch::Receiver<bool>,
) -> ActiveResourceWatcher {
    let (cancel_tx, cancel_rx) = watch::channel(false);
    let mut handles = vec![spawn_cancel_relay(cluster_cancel_rx, cancel_tx.clone())];
    let mut watcher_ids = Vec::new();

    macro_rules! spawn_typed {
        ($k8s:ty, $id:expr, $prefix:expr, $mapper:expr, $wrap:expr) => {{
            watcher_ids.push($id.to_string());
            let tx = watch_tx.clone();
            let ctx = TypedWatcherContext {
                watcher_id: $id.to_string(),
                client: client.clone(),
                tracker: health_tracker.clone(),
                cancel_rx: cancel_rx.clone(),
                key_prefix: $prefix,
            };
            let handle = tokio::spawn(watch_resource_typed::<$k8s, _, _, _, _>(
                ctx,
                $mapper,
                move |update| {
                    let tx = tx.clone();
                    let payload = ($wrap)(update);
                    async move { tx.send(payload).await.is_ok() }
                },
            ))
            .abort_handle();
            handles.push(handle);
        }};
    }

    match kind {
        WatchResourceKind::Namespaces => {
            spawn_typed!(
                Namespace,
                "namespaces:Namespace",
                None,
                map_namespace,
                ResourceWatchPayload::Namespaces
            );
        }
        WatchResourceKind::Deployments => {
            spawn_typed!(
                Deployment,
                "deployments:Deployment",
                None,
                map_deployment,
                ResourceWatchPayload::Deployments
            );
        }
        WatchResourceKind::StatefulSets => {
            spawn_typed!(
                StatefulSet,
                "statefulsets:StatefulSet",
                None,
                map_statefulset,
                ResourceWatchPayload::StatefulSets
            );
        }
        WatchResourceKind::DaemonSets => {
            spawn_typed!(
                DaemonSet,
                "daemonsets:DaemonSet",
                None,
                map_daemonset,
                ResourceWatchPayload::DaemonSets
            );
        }
        WatchResourceKind::ReplicaSets => {
            spawn_typed!(
                ReplicaSet,
                "replicasets:ReplicaSet",
                None,
                map_replicaset,
                ResourceWatchPayload::ReplicaSets
            );
        }
        WatchResourceKind::Jobs => {
            spawn_typed!(Job, "jobs:Job", None, map_job, ResourceWatchPayload::Jobs);
        }
        WatchResourceKind::CronJobs => {
            spawn_typed!(
                CronJob,
                "cronjobs:CronJob",
                None,
                map_cronjob,
                ResourceWatchPayload::CronJobs
            );
        }
        WatchResourceKind::Pods => {
            spawn_typed!(Pod, "pods:Pod", None, map_pod, ResourceWatchPayload::Pods);
            let tx = watch_tx.clone();
            let metrics_handle =
                tokio::spawn(poll_pod_metrics_typed(client, cancel_rx, move |metrics| {
                    let tx = tx.clone();
                    async move {
                        tx.send(ResourceWatchPayload::PodMetrics(metrics))
                            .await
                            .is_ok()
                    }
                }))
                .abort_handle();
            handles.push(metrics_handle);
        }
        WatchResourceKind::Services => {
            spawn_typed!(
                Service,
                "services:Service",
                None,
                map_service,
                ResourceWatchPayload::Services
            );
            spawn_typed!(
                Endpoints,
                "services:Endpoints",
                None,
                extract_endpoints_summary,
                ResourceWatchPayload::ServiceEndpoints
            );
        }
        WatchResourceKind::Ingresses => {
            spawn_typed!(
                Ingress,
                "ingresses:Ingress",
                None,
                map_ingress,
                ResourceWatchPayload::Ingresses
            );
        }
        WatchResourceKind::ConfigMaps => {
            spawn_typed!(
                ConfigMap,
                "configmaps:ConfigMap",
                None,
                format_configmap,
                ResourceWatchPayload::ConfigMaps
            );
        }
        WatchResourceKind::Secrets => {
            spawn_typed!(
                Secret,
                "secrets:Secret",
                None,
                format_secret,
                ResourceWatchPayload::Secrets
            );
        }
        WatchResourceKind::PersistentVolumes => {
            spawn_typed!(
                PersistentVolume,
                "pvs:PersistentVolume",
                None,
                format_pv,
                ResourceWatchPayload::PersistentVolumes
            );
        }
        WatchResourceKind::PersistentVolumeClaims => {
            spawn_typed!(
                PersistentVolumeClaim,
                "pvcs:PersistentVolumeClaim",
                None,
                format_pvc,
                ResourceWatchPayload::PersistentVolumeClaims
            );
        }
        WatchResourceKind::StorageClasses => {
            spawn_typed!(
                StorageClass,
                "storageclasses:StorageClass",
                None,
                format_storage_class,
                ResourceWatchPayload::StorageClasses
            );
        }
        WatchResourceKind::Hpas => {
            spawn_typed!(
                HorizontalPodAutoscaler,
                "hpas:HorizontalPodAutoscaler",
                None,
                map_hpa,
                ResourceWatchPayload::Hpas
            );
        }
        WatchResourceKind::NetworkPolicies => {
            spawn_typed!(
                NetworkPolicy,
                "networkpolicies:NetworkPolicy",
                Some("NetworkPolicy"),
                format_network_policy,
                ResourceWatchPayload::NetworkPolicies
            );
        }
        WatchResourceKind::PodSecurity => {
            watcher_ids.push("podsecurity:Namespace".to_string());
            let tx = watch_tx.clone();
            let handle = tokio::spawn(watch_resource_typed_filtered::<Namespace, _, _, _, _, _>(
                TypedWatcherContext {
                    watcher_id: "podsecurity:Namespace".to_string(),
                    client,
                    tracker: health_tracker,
                    cancel_rx,
                    key_prefix: Some("PodSecurity"),
                },
                format_pod_security_namespace,
                deleted_pod_security_placeholder,
                move |update| {
                    let tx = tx.clone();
                    async move {
                        tx.send(ResourceWatchPayload::PodSecurity(update))
                            .await
                            .is_ok()
                    }
                },
            ))
            .abort_handle();
            handles.push(handle);
        }
        WatchResourceKind::ResourceQuotas => {
            spawn_typed!(
                ResourceQuota,
                "resourcequotas:ResourceQuota",
                Some("ResourceQuota"),
                format_resource_quota,
                |update| ResourceWatchPayload::ResourceQuotas {
                    prefix: "ResourceQuota",
                    update,
                }
            );
            spawn_typed!(
                LimitRange,
                "resourcequotas:LimitRange",
                Some("LimitRange"),
                format_limit_range,
                |update| ResourceWatchPayload::ResourceQuotas {
                    prefix: "LimitRange",
                    update,
                }
            );
        }
        WatchResourceKind::AdmissionWebhooks => {
            spawn_typed!(
                ValidatingWebhookConfiguration,
                "webhooks:ValidatingWebhookConfiguration",
                Some("ValidatingWebhookConfiguration"),
                format_val_webhook,
                |update| ResourceWatchPayload::AdmissionWebhooks {
                    prefix: "ValidatingWebhookConfiguration",
                    update,
                }
            );
            spawn_typed!(
                MutatingWebhookConfiguration,
                "webhooks:MutatingWebhookConfiguration",
                Some("MutatingWebhookConfiguration"),
                format_mut_webhook,
                |update| ResourceWatchPayload::AdmissionWebhooks {
                    prefix: "MutatingWebhookConfiguration",
                    update,
                }
            );
        }
        WatchResourceKind::ServiceAccounts => {
            spawn_typed!(
                ServiceAccount,
                "rbac:ServiceAccount",
                None,
                map_service_account,
                ResourceWatchPayload::ServiceAccounts
            );
        }
        WatchResourceKind::Roles => {
            spawn_typed!(
                Role,
                "rbac:Role",
                None,
                map_role,
                ResourceWatchPayload::Roles
            );
        }
        WatchResourceKind::RoleBindings => {
            spawn_typed!(
                RoleBinding,
                "rbac:RoleBinding",
                None,
                map_role_binding,
                ResourceWatchPayload::RoleBindings
            );
        }
        WatchResourceKind::ClusterRoles => {
            spawn_typed!(
                ClusterRole,
                "rbac:ClusterRole",
                None,
                map_cluster_role,
                ResourceWatchPayload::ClusterRoles
            );
        }
        WatchResourceKind::ClusterRoleBindings => {
            spawn_typed!(
                ClusterRoleBinding,
                "rbac:ClusterRoleBinding",
                None,
                map_cluster_role_binding,
                ResourceWatchPayload::ClusterRoleBindings
            );
        }
        WatchResourceKind::SecurityOverview => {
            spawn_typed!(
                NetworkPolicy,
                "security:NetworkPolicy",
                Some("NetworkPolicy"),
                format_network_policy,
                |update| ResourceWatchPayload::SecurityOverview {
                    prefix: "NetworkPolicy",
                    update,
                }
            );
            spawn_typed!(
                ResourceQuota,
                "security:ResourceQuota",
                Some("ResourceQuota"),
                format_resource_quota,
                |update| ResourceWatchPayload::SecurityOverview {
                    prefix: "ResourceQuota",
                    update,
                }
            );
            spawn_typed!(
                LimitRange,
                "security:LimitRange",
                Some("LimitRange"),
                format_limit_range,
                |update| ResourceWatchPayload::SecurityOverview {
                    prefix: "LimitRange",
                    update,
                }
            );
            spawn_typed!(
                ValidatingWebhookConfiguration,
                "security:ValidatingWebhookConfiguration",
                Some("ValidatingWebhookConfiguration"),
                format_val_webhook,
                |update| ResourceWatchPayload::SecurityOverview {
                    prefix: "ValidatingWebhookConfiguration",
                    update,
                }
            );
            spawn_typed!(
                MutatingWebhookConfiguration,
                "security:MutatingWebhookConfiguration",
                Some("MutatingWebhookConfiguration"),
                format_mut_webhook,
                |update| ResourceWatchPayload::SecurityOverview {
                    prefix: "MutatingWebhookConfiguration",
                    update,
                }
            );
            let tx = watch_tx.clone();
            watcher_ids.push("security:PodSecurity".to_string());
            let handle = tokio::spawn(watch_resource_typed_filtered::<Namespace, _, _, _, _, _>(
                TypedWatcherContext {
                    watcher_id: "security:PodSecurity".to_string(),
                    client,
                    tracker: health_tracker,
                    cancel_rx,
                    key_prefix: Some("PodSecurity"),
                },
                format_pod_security_namespace,
                deleted_pod_security_placeholder,
                move |update| {
                    let tx = tx.clone();
                    async move {
                        tx.send(ResourceWatchPayload::SecurityOverview {
                            prefix: "PodSecurity",
                            update,
                        })
                        .await
                        .is_ok()
                    }
                },
            ))
            .abort_handle();
            handles.push(handle);
        }
        WatchResourceKind::Nodes => {
            spawn_typed!(
                Node,
                "nodes:Node",
                None,
                map_node,
                ResourceWatchPayload::Nodes
            );
        }
        WatchResourceKind::Events => {
            spawn_typed!(
                Event,
                "events:Event",
                None,
                format_event,
                ResourceWatchPayload::Events
            );
        }
    }

    ActiveResourceWatcher::new(cancel_tx, handles).with_watcher_ids(watcher_ids)
}

pub(super) fn deleted_pod_security_placeholder(ns: &Namespace) -> PolicyInfo {
    PolicyInfo {
        uid: ns.metadata.uid.clone().unwrap_or_default(),
        name: ns.metadata.name.clone().unwrap_or_default(),
        r#type: "Pod Security".to_string(),
        scope: "Namespace".to_string(),
        namespace: ns.metadata.name.clone().unwrap_or_default(),
        status: String::new(),
        mode: String::new(),
        violations: 0,
        last_updated: String::new(),
        description: String::new(),
        rules: String::new(),
        kind: "PodSecurity".to_string(),
    }
}
