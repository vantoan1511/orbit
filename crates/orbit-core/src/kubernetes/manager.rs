use std::collections::HashMap;
use http::Uri;
use kube::{Client, config::{Kubeconfig, KubeConfigOptions, Config}};
use serde::{Deserialize, Serialize};
use crate::kubernetes::kubeconfig_import::{
    AddClusterOutcome, AddClusterRequest, AddClusterSource, ClusterConfigSource,
    ClusterEditDetails, UpdateClusterOutcome, UpdateClusterRequest, extract_cluster_edit_details,
    filter_kubeconfig_yaml, parse_kubeconfig_contexts, patch_kubeconfig_context_yaml,
};
use crate::kubernetes::crds::CrdInfo;
use crate::kubernetes::models::{ClusterInfo, UserProfileInfo};
use crate::config::OrbitConfig;


pub const DEFAULT_MAX_CONCURRENT_CLUSTERS: usize = 5;

pub struct PooledClusterConnection {
    pub client: Client,
    pub healthy: bool,
    pub k8s_version: Option<String>,
    pub last_active_seq: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClusterSwitchOutcome {
    pub context_name: String,
    pub healthy: bool,
    pub k8s_version: Option<String>,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClusterDisconnectOutcome {
    pub previous_context: Option<String>,
    #[serde(default)]
    pub next_active_context: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActiveContextSyncChange {
    None,
    Unchanged,
    CredentialsOrEndpointChanged { context_name: String },
    Removed { context_name: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PooledContextSyncChange {
    CredentialsOrEndpointChanged { context_name: String },
    Removed { context_name: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KubeconfigSyncOutcome {
    /// No effective change to cluster list, active/pooled context credentials/endpoint, or error state.
    NoChange,
    /// One or more existing watched files failed to read or parse (or were transiently empty).
    /// Last-known valid `kubeconfig`, `context_sources`, and pooled connections are preserved.
    TransientError { errors: Vec<String> },
    /// Successfully reloaded and committed updated kubeconfig state.
    Updated {
        added_contexts: Vec<String>,
        removed_contexts: Vec<String>,
        active_change: ActiveContextSyncChange,
        pooled_changes: Vec<PooledContextSyncChange>,
    },
}

pub type PortForwardTaskHandle = (tokio::sync::oneshot::Sender<()>, tokio::task::JoinHandle<()>);

pub struct KubeManager {
    pub kubeconfig: Option<Kubeconfig>,
    pub active_context: Option<String>,
    pub connections: HashMap<String, PooledClusterConnection>,
    pub port_forward_cancel: HashMap<String, HashMap<String, PortForwardTaskHandle>>,
    pub config: OrbitConfig,
    pub kubeconfig_error: Option<String>,
    pub crd_cache: HashMap<String, Vec<CrdInfo>>,
    pub context_sources: HashMap<String, ClusterConfigSource>,
    pool_activity_seq: u64,
}

impl KubeManager {
    pub fn new_empty(config: OrbitConfig) -> Self {
        Self::new_from_kubeconfig(None, config)
    }

    pub fn new_from_kubeconfig(kubeconfig: Option<Kubeconfig>, config: OrbitConfig) -> Self {
        Self {
            kubeconfig,
            active_context: None,
            connections: HashMap::new(),
            port_forward_cancel: HashMap::new(),
            config,
            kubeconfig_error: None,
            crd_cache: HashMap::new(),
            context_sources: HashMap::new(),
            pool_activity_seq: 0,
        }
    }

    fn next_pool_seq(&mut self) -> u64 {
        self.pool_activity_seq = self.pool_activity_seq.saturating_add(1);
        self.pool_activity_seq
    }

    pub fn is_cluster_connected(&self, cluster_id: &str) -> bool {
        self.connections.get(cluster_id).is_some_and(|c| c.healthy)
    }

    pub fn connected_cluster_ids(&self) -> Vec<String> {
        let mut entries: Vec<(&str, u64)> = self
            .connections
            .iter()
            .filter(|(_, conn)| conn.healthy)
            .map(|(id, conn)| (id.as_str(), conn.last_active_seq))
            .collect();
        entries.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        entries.into_iter().map(|(id, _)| id.to_string()).collect()
    }

    pub fn has_active_port_forwards(&self, cluster_id: &str) -> bool {
        self.port_forward_cancel
            .get(cluster_id)
            .is_some_and(|m| !m.is_empty())
    }

    pub fn activate_pooled_context(&mut self, context_name: &str) -> Option<ClusterSwitchOutcome> {
        let is_healthy = self.is_cluster_connected(context_name);
        if !is_healthy {
            return None;
        }
        let seq = self.next_pool_seq();
        let conn = self.connections.get_mut(context_name)?;
        conn.last_active_seq = seq;
        let k8s_version = conn.k8s_version.clone();
        self.active_context = Some(context_name.to_string());
        Some(ClusterSwitchOutcome {
            context_name: context_name.to_string(),
            healthy: true,
            k8s_version,
            error_message: None,
        })
    }

    pub fn register_pooled_connection(
        &mut self,
        context_name: String,
        client: Client,
        outcome: &ClusterSwitchOutcome,
        make_active: bool,
    ) {
        let seq = self.next_pool_seq();
        self.connections.insert(
            context_name.clone(),
            PooledClusterConnection {
                client,
                healthy: outcome.healthy,
                k8s_version: outcome.k8s_version.clone(),
                last_active_seq: seq,
            },
        );
        if make_active {
            self.active_context = Some(context_name);
        }
    }

    pub fn replace_pooled_client_preserving_seq(
        &mut self,
        context_name: &str,
        client: Client,
        outcome: &ClusterSwitchOutcome,
    ) -> bool {
        let Some(conn) = self.connections.get_mut(context_name) else {
            return false;
        };
        conn.client = client;
        conn.healthy = outcome.healthy;
        conn.k8s_version = outcome.k8s_version.clone();
        true
    }

    pub fn mark_cluster_unhealthy(&mut self, context_name: &str) {
        if let Some(conn) = self.connections.get_mut(context_name) {
            conn.healthy = false;
        }
    }

    /// Selects the least-recently-active non-active pooled cluster for eviction when
    /// the connection pool exceeds `max_clusters`. Clusters with active port-forwards
    /// or where `is_protected(id)` returns `true` are never evicted (soft cap).
    pub fn select_lru_eviction_candidate(
        &self,
        max_clusters: usize,
        is_protected: impl Fn(&str) -> bool,
    ) -> Option<String> {
        if self.connections.len() <= max_clusters {
            return None;
        }
        let active = self.active_context.as_deref();
        self.connections
            .iter()
            .filter(|(id, _)| {
                active != Some(id.as_str())
                    && !self.has_active_port_forwards(id)
                    && !is_protected(id)
            })
            .min_by_key(|(id, conn)| (conn.last_active_seq, id.as_str()))
            .map(|(id, _)| id.clone())
    }

    pub fn classify_kubeconfig_path(file_path: &str) -> ClusterConfigSource {
        let normalized = OrbitConfig::normalize_path(file_path);
        if let Some(config_dir) = OrbitConfig::config_dir() {
            let managed_dir = OrbitConfig::normalize_path(
                &config_dir.join("kubeconfigs").to_string_lossy(),
            );
            let is_managed = if cfg!(windows) {
                let norm_lc = normalized.to_ascii_lowercase();
                let dir_lc = managed_dir.to_ascii_lowercase();
                norm_lc.starts_with(&format!("{dir_lc}/"))
            } else {
                normalized.starts_with(&format!("{managed_dir}/"))
            };
            if is_managed {
                return ClusterConfigSource::OrbitManaged {
                    file_path: normalized,
                };
            }
        }
        ClusterConfigSource::External {
            file_path: Some(normalized),
        }
    }

    pub fn kubeconfig_load_error(&self) -> Option<&str> {
        self.kubeconfig_error.as_deref()
    }

    pub async fn new() -> Self {
        let config = OrbitConfig::load();

        let mut manager = Self::new_empty(config);
        manager.reload_kubeconfigs();
        manager
    }

    /// Re-reads the default kubeconfig and merges persisted custom kubeconfig paths.
    pub fn reload_kubeconfigs(&mut self) {
        let (staged_config, staged_sources, errors) = self.stage_kubeconfigs_from_sources(false);
        self.kubeconfig = staged_config;
        self.context_sources = staged_sources;
        self.kubeconfig_error = errors.into_iter().next();
    }

    pub fn get_clusters(&self) -> Vec<ClusterInfo> {
        let mut clusters = Vec::new();
        let customizations = self.config.cluster_customizations();

        if let Some(ref config) = self.kubeconfig {
            for ctx in &config.contexts {
                let status = if self.is_cluster_connected(&ctx.name) {
                    "healthy".to_string()
                } else {
                    "offline".to_string()
                };

                let server_url = ctx
                    .context
                    .as_ref()
                    .and_then(|c| config.clusters.iter().find(|cl| cl.name == c.cluster))
                    .and_then(|cl| cl.cluster.as_ref())
                    .and_then(|cl| cl.server.clone());

                let custom = customizations.get(&ctx.name);

                clusters.push(ClusterInfo {
                    id: ctx.name.clone(),
                    name: ctx.name.clone(),
                    status,
                    alias: custom.and_then(|c| c.alias.clone()),
                    tags: custom.map(|c| c.tags.clone()).unwrap_or_default(),
                    color: custom.and_then(|c| c.color.clone()),
                    description: custom.and_then(|c| c.description.clone()),
                    server_url,
                    safe_mode: custom.is_some_and(|c| c.safe_mode),
                });
            }
        }
        clusters
    }

    pub fn user_profile_for_context(&self, context_name: Option<&str>) -> UserProfileInfo {
        let active_context = context_name.map(ToString::to_string);
        let mut user_name = None;
        let mut cluster_name = None;
        let mut auth_type = "None".to_string();
        let mut server_url = None;

        if let (Some(config), Some(ctx_name)) = (&self.kubeconfig, &active_context) {
            let named_ctx = config.contexts.iter().find(|c| &c.name == ctx_name);
            let ctx = named_ctx.and_then(|c| c.context.as_ref());

            if let Some(ctx) = ctx {
                user_name = ctx.user.clone();
                cluster_name = Some(ctx.cluster.clone());

                if let Some(u_name) = &user_name {
                    let named_auth = config.auth_infos.iter().find(|a| &a.name == u_name);
                    let auth = named_auth.and_then(|a| a.auth_info.as_ref());
                    auth_type = crate::kubernetes::kubeconfig_import::detect_auth_type(auth).to_string();
                }

                if let Some(c_name) = &cluster_name {
                    let named_cl = config.clusters.iter().find(|cl| &cl.name == c_name);
                    let cl = named_cl.and_then(|cl| cl.cluster.as_ref());
                    if let Some(cl) = cl {
                        server_url = cl.server.clone();
                    }
                }
            }
        }

        let kubeconfig_paths = resolve_kubeconfig_paths_from_env(
            std::env::var_os("KUBECONFIG").as_deref(),
            std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .as_deref(),
            &self.config.custom_kubeconfig_paths(),
        );

        let k8s_version = active_context.as_deref().map(|ctx_name| {
            if self.is_cluster_connected(ctx_name) {
                "Connected".to_string()
            } else {
                "Offline".to_string()
            }
        });

        UserProfileInfo {
            active_context,
            user_name,
            auth_type,
            cluster_name,
            server_url,
            kubeconfig_paths,
            k8s_version,
        }
    }

    pub fn get_user_profile(&self) -> UserProfileInfo {
        self.user_profile_for_context(self.active_context.as_deref())
    }

    pub async fn refresh_active_cluster_health(&mut self) {
        let Some(active_ctx) = self.active_context.clone() else {
            return;
        };
        let Some(client) = self.connections.get(&active_ctx).map(|c| c.client.clone()) else {
            return;
        };
        let healthy = client.apiserver_version().await.is_ok();
        if let Some(conn) = self.connections.get_mut(&active_ctx) {
            conn.healthy = healthy;
        }
    }

    /// Resolves outbound proxy URI from given proxy settings configuration.
    pub fn resolve_proxy_uri(proxy_settings: &serde_json::Value) -> Option<Uri> {
        if !proxy_settings.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false) {
            return None;
        }

        let proxy_str = proxy_settings
            .get("httpsProxy")
            .and_then(|v| v.as_str())
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                proxy_settings
                    .get("httpProxy")
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
            })?;

        proxy_str.parse::<Uri>().ok()
    }

    /// Checks whether a given host should bypass the proxy according to the `no_proxy` rules.
    pub fn should_bypass_proxy(no_proxy: &str, target_host: &str) -> bool {
        let trimmed_host = target_host.trim().to_lowercase();
        if trimmed_host.is_empty() {
            return false;
        }

        for item in no_proxy.split(',') {
            let item = item.trim().to_lowercase();
            if item.is_empty() {
                continue;
            }
            if item == "*" {
                return true;
            }
            let item_clean = item.strip_prefix('.').unwrap_or(&item);
            if trimmed_host == item_clean || trimmed_host.ends_with(&format!(".{}", item_clean)) {
                return true;
            }
        }

        false
    }

    /// Rewrites unspecified bind hosts (`0.0.0.0`, `[::]`) to loopback (`127.0.0.1`, `[::1]`)
    /// so local clusters generated by tools like `k3d` connect cleanly on Windows Winsock.
    pub fn normalize_unspecified_cluster_url(cluster_url: &Uri) -> Uri {
        let replacement_host = match cluster_url.host() {
            Some("0.0.0.0") => "127.0.0.1",
            Some("[::]") => "[::1]",
            _ => return cluster_url.clone(),
        };

        let authority_str = match cluster_url.port_u16() {
            Some(port) => format!("{replacement_host}:{port}"),
            None => replacement_host.to_string(),
        };

        let Ok(authority) = authority_str.parse::<http::uri::Authority>() else {
            return cluster_url.clone();
        };

        let mut parts = cluster_url.clone().into_parts();
        parts.authority = Some(authority);
        Uri::from_parts(parts).unwrap_or_else(|_| cluster_url.clone())
    }

    /// Resolves outbound proxy URI from proxy settings, checking if the cluster URL host is in the bypass list.
    pub fn resolve_proxy_uri_for_cluster(
        proxy_settings: &serde_json::Value,
        cluster_url: &Uri,
    ) -> Option<Uri> {
        if !proxy_settings.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false) {
            return None;
        }

        if let Some(host) = cluster_url.host()
            && let Some(no_proxy) = proxy_settings.get("noProxy").and_then(|v| v.as_str())
            && Self::should_bypass_proxy(no_proxy, host)
        {
            return None;
        }

        Self::resolve_proxy_uri(proxy_settings)
    }

    fn format_kube_connection_error(err: &kube::Error) -> String {
        format!("Failed to reach cluster API server: {err}")
    }

    /// Returns deduplicated external linked kubeconfig file paths to watch.
    pub fn watched_kubeconfig_paths(&self) -> Vec<std::path::PathBuf> {
        let managed_dir = OrbitConfig::config_dir().map(|d| d.join("kubeconfigs"));
        crate::kubernetes::kubeconfig_watcher::resolve_watched_kubeconfig_paths(
            std::env::var_os("KUBECONFIG").as_deref(),
            std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .as_deref(),
            &self.config.custom_kubeconfig_paths(),
            managed_dir.as_deref(),
        )
    }

    fn stage_kubeconfigs_from_sources(
        &self,
        treat_empty_as_error: bool,
    ) -> (
        Option<Kubeconfig>,
        HashMap<String, ClusterConfigSource>,
        Vec<String>,
    ) {
        let mut staged_config: Option<Kubeconfig> = None;
        let mut staged_sources: HashMap<String, ClusterConfigSource> = HashMap::new();
        let mut errors = Vec::new();

        let load_and_merge = |path: &std::path::Path,
                              target: &mut Option<Kubeconfig>,
                              sources: &mut HashMap<String, ClusterConfigSource>,
                              errs: &mut Vec<String>| {
            if !path.exists() {
                return;
            }
            if !path.is_file() {
                errs.push(format!(
                    "Kubeconfig path '{}' is not a file",
                    path.display()
                ));
                return;
            }
            let raw = match std::fs::read_to_string(path) {
                Ok(content) => content,
                Err(err) => {
                    errs.push(format!(
                        "Failed to read kubeconfig '{}': {err}",
                        path.display()
                    ));
                    return;
                }
            };
            if treat_empty_as_error && raw.trim().is_empty() {
                errs.push(format!("Kubeconfig '{}' is empty", path.display()));
                return;
            }
            match Kubeconfig::read_from(path) {
                Ok(parsed) => {
                    let source = Self::classify_kubeconfig_path(&path.to_string_lossy());
                    Self::merge_single_kubeconfig(target, sources, parsed, source);
                }
                Err(err) => {
                    errs.push(format!(
                        "Failed to parse kubeconfig '{}': {err}",
                        path.display()
                    ));
                }
            }
        };

        // Stage OrbitManaged pasted YAML imports first so external watched files
        // can never overwrite them on context name collision.
        for path in self.config.custom_kubeconfig_paths() {
            if matches!(
                Self::classify_kubeconfig_path(&path),
                ClusterConfigSource::OrbitManaged { .. }
            ) {
                load_and_merge(
                    std::path::Path::new(&path),
                    &mut staged_config,
                    &mut staged_sources,
                    &mut errors,
                );
            }
        }

        // Stage external linked kubeconfig files (KUBECONFIG / ~/.kube/config / external custom paths).
        for path in self.watched_kubeconfig_paths() {
            load_and_merge(&path, &mut staged_config, &mut staged_sources, &mut errors);
        }

        (staged_config, staged_sources, errors)
    }

    /// Transactionally reloads linked kubeconfigs and OrbitManaged files into a staged config.
    /// - Preserves `OrbitManaged` contexts ahead of external watched contexts.
    /// - Keeps previous valid `self.kubeconfig` & `self.context_sources` intact if any
    ///   existing watched file is transiently empty or fails to parse.
    /// - Computes `ActiveContextSyncChange` via `context_connection_fingerprint`.
    pub fn reload_kubeconfigs_live(&mut self) -> KubeconfigSyncOutcome {
        let (staged_config, staged_sources, errors) = self.stage_kubeconfigs_from_sources(true);
        if !errors.is_empty() {
            return KubeconfigSyncOutcome::TransientError { errors };
        }

        let old_names: Vec<String> = self
            .kubeconfig
            .as_ref()
            .map(|c| c.contexts.iter().map(|ctx| ctx.name.clone()).collect())
            .unwrap_or_default();
        let new_names: Vec<String> = staged_config
            .as_ref()
            .map(|c| c.contexts.iter().map(|ctx| ctx.name.clone()).collect())
            .unwrap_or_default();

        let added_contexts: Vec<String> = new_names
            .iter()
            .filter(|name| !old_names.contains(name))
            .cloned()
            .collect();
        let removed_contexts: Vec<String> = old_names
            .iter()
            .filter(|name| !new_names.contains(name))
            .cloned()
            .collect();

        let active_change = match self.active_context.as_deref() {
            None => ActiveContextSyncChange::None,
            Some(active_ctx) => {
                let old_fp = self.kubeconfig.as_ref().and_then(|c| {
                    crate::kubernetes::kubeconfig_watcher::context_connection_fingerprint(
                        c, active_ctx,
                    )
                });
                let new_fp = staged_config.as_ref().and_then(|c| {
                    crate::kubernetes::kubeconfig_watcher::context_connection_fingerprint(
                        c, active_ctx,
                    )
                });
                match (old_fp, new_fp) {
                    (_, None) => ActiveContextSyncChange::Removed {
                        context_name: active_ctx.to_string(),
                    },
                    (Some(a), Some(b)) if a == b => ActiveContextSyncChange::Unchanged,
                    (Some(_), Some(_)) | (None, Some(_)) => {
                        ActiveContextSyncChange::CredentialsOrEndpointChanged {
                            context_name: active_ctx.to_string(),
                        }
                    }
                }
            }
        };

        let mut pooled_changes = Vec::new();
        let active_ctx_ref = self.active_context.as_deref();
        let mut pooled_ids: Vec<String> = self
            .connections
            .keys()
            .filter(|id| Some(id.as_str()) != active_ctx_ref)
            .cloned()
            .collect();
        pooled_ids.sort();
        for ctx_id in pooled_ids {
            let old_fp = self.kubeconfig.as_ref().and_then(|c| {
                crate::kubernetes::kubeconfig_watcher::context_connection_fingerprint(c, &ctx_id)
            });
            let new_fp = staged_config.as_ref().and_then(|c| {
                crate::kubernetes::kubeconfig_watcher::context_connection_fingerprint(c, &ctx_id)
            });
            match (old_fp, new_fp) {
                (_, None) => pooled_changes.push(PooledContextSyncChange::Removed {
                    context_name: ctx_id,
                }),
                (Some(a), Some(b)) if a == b => {}
                (Some(_), Some(_)) | (None, Some(_)) => {
                    pooled_changes.push(PooledContextSyncChange::CredentialsOrEndpointChanged {
                        context_name: ctx_id,
                    });
                }
            }
        }

        let had_error = self.kubeconfig_error.is_some();
        let active_changed = matches!(
            active_change,
            ActiveContextSyncChange::CredentialsOrEndpointChanged { .. }
                | ActiveContextSyncChange::Removed { .. }
        );
        let config_json_changed = serde_json::to_value(&self.kubeconfig).ok()
            != serde_json::to_value(&staged_config).ok();

        if !had_error
            && added_contexts.is_empty()
            && removed_contexts.is_empty()
            && !active_changed
            && pooled_changes.is_empty()
            && self.context_sources == staged_sources
            && !config_json_changed
        {
            return KubeconfigSyncOutcome::NoChange;
        }

        self.kubeconfig = staged_config;
        self.context_sources = staged_sources;
        self.kubeconfig_error = None;

        KubeconfigSyncOutcome::Updated {
            added_contexts,
            removed_contexts,
            active_change,
            pooled_changes,
        }
    }

    /// Builds a `kube::Client` for `context_name` from a cloned `Kubeconfig` and probes
    /// `apiserver_version()` with a 10s timeout. Callers can invoke this without holding
    /// a `KubeManager` lock across network or exec-plugin awaits.
    pub async fn build_client_and_probe_for_context(
        config: Kubeconfig,
        proxy_settings: &serde_json::Value,
        context_name: &str,
    ) -> Result<(Client, ClusterSwitchOutcome), String> {
        if !config.contexts.iter().any(|c| c.name == context_name) {
            return Err(format!("Context '{context_name}' not found in kubeconfig"));
        }

        let options = KubeConfigOptions {
            context: Some(context_name.to_string()),
            ..Default::default()
        };

        let mut client_config = Config::from_custom_kubeconfig(config, &options)
            .await
            .map_err(|e| format!("Failed to create client config: {e}"))?;

        client_config.cluster_url =
            Self::normalize_unspecified_cluster_url(&client_config.cluster_url);

        if let Some(proxy_uri) =
            Self::resolve_proxy_uri_for_cluster(proxy_settings, &client_config.cluster_url)
        {
            client_config.proxy_url = Some(proxy_uri);
        }

        let client = Client::try_from(client_config)
            .map_err(|e| format!("Failed to build client: {e}"))?;

        let (healthy, k8s_version, error_message) = match tokio::time::timeout(
            std::time::Duration::from_secs(10),
            client.apiserver_version(),
        )
        .await
        {
            Ok(Ok(info)) => (true, Some(info.git_version), None),
            Ok(Err(err)) => (false, None, Some(Self::format_kube_connection_error(&err))),
            Err(_elapsed) => (
                false,
                None,
                Some("Connection timed out after 10s while reaching cluster API server".to_string()),
            ),
        };

        Ok((
            client,
            ClusterSwitchOutcome {
                context_name: context_name.to_string(),
                healthy,
                k8s_version,
                error_message,
            },
        ))
    }

    async fn build_client_and_probe(
        &self,
        context_name: &str,
    ) -> Result<(Client, ClusterSwitchOutcome), String> {
        let config = self
            .kubeconfig
            .as_ref()
            .ok_or_else(|| "No kubeconfig loaded".to_string())?
            .clone();
        Self::build_client_and_probe_for_context(config, &self.config.proxy_settings(), context_name)
            .await
    }

    pub async fn switch_context_with_status(
        &mut self,
        context_name: &str,
    ) -> Result<ClusterSwitchOutcome, String> {
        if let Some(outcome) = self.activate_pooled_context(context_name) {
            return Ok(outcome);
        }
        let (client, outcome) = self.build_client_and_probe(context_name).await?;
        self.register_pooled_connection(context_name.to_string(), client, &outcome, true);
        Ok(outcome)
    }

    /// Seamlessly rebuilds the pooled client for `self.active_context` from the already-updated
    /// `self.kubeconfig` and probes `apiserver_version()` (10s timeout) WITHOUT canceling
    /// active port-forwards, log streams, or pod terminals.
    pub async fn refresh_active_client_from_kubeconfig(
        &mut self,
    ) -> Result<ClusterSwitchOutcome, String> {
        let context_name = self
            .active_context
            .clone()
            .ok_or_else(|| "No active context to refresh".to_string())?;
        let (client, outcome) = self.build_client_and_probe(&context_name).await?;
        self.register_pooled_connection(context_name, client, &outcome, true);
        Ok(outcome)
    }

    fn cancel_cluster_port_forwards_sync(&mut self, cluster_id: &str) {
        if let Some(mut tunnels) = self.port_forward_cancel.remove(cluster_id) {
            for (_, (tx, handle)) in tunnels.drain() {
                let _ = tx.send(());
                handle.abort();
            }
        }
    }

    pub fn cancel_active_tasks(&mut self) {
        for (_, mut tunnels) in self.port_forward_cancel.drain() {
            for (_, (tx, handle)) in tunnels.drain() {
                let _ = tx.send(());
                handle.abort();
            }
        }
    }

    pub fn cached_crds(&self, context: &str) -> Option<&Vec<CrdInfo>> {
        self.crd_cache.get(context)
    }

    pub fn set_cached_crds(&mut self, context: String, crds: Vec<CrdInfo>) {
        self.crd_cache.insert(context, crds);
    }

    pub fn invalidate_cached_crds(&mut self, context: &str) {
        self.crd_cache.remove(context);
    }

    pub fn disconnect_cluster(&mut self, context_name: &str) -> ClusterDisconnectOutcome {
        let was_active = self.active_context.as_deref() == Some(context_name);
        let existed = was_active
            || self.connections.contains_key(context_name)
            || self.port_forward_cancel.contains_key(context_name);

        self.cancel_cluster_port_forwards_sync(context_name);
        self.connections.remove(context_name);
        self.crd_cache.remove(context_name);

        let next_active_context = if was_active {
            let next = self.connected_cluster_ids().into_iter().next();
            self.active_context = next.clone();
            next
        } else {
            self.active_context.clone()
        };

        ClusterDisconnectOutcome {
            previous_context: existed.then(|| context_name.to_string()),
            next_active_context,
        }
    }

    pub fn disconnect_active_cluster(&mut self) -> ClusterDisconnectOutcome {
        let Some(active) = self.active_context.clone() else {
            return ClusterDisconnectOutcome {
                previous_context: None,
                next_active_context: None,
            };
        };
        self.disconnect_cluster(&active)
    }

    pub async fn reconnect_active_cluster(&mut self) -> Result<ClusterSwitchOutcome, String> {
        let context_name = self
            .active_context
            .clone()
            .ok_or_else(|| "No active cluster selected".to_string())?;
        self.switch_context_with_status(&context_name).await
    }

    pub async fn switch_context(&mut self, context_name: &str) -> Result<(), String> {
        self.switch_context_with_status(context_name)
            .await
            .map(|_| ())
    }

    fn merge_single_kubeconfig(
        target: &mut Option<Kubeconfig>,
        target_sources: &mut HashMap<String, ClusterConfigSource>,
        new_config: Kubeconfig,
        source: ClusterConfigSource,
    ) {
        if let Some(current) = target {
            let new_contexts: Vec<_> = new_config
                .contexts
                .into_iter()
                .filter(|ctx| !current.contexts.iter().any(|c| c.name == ctx.name))
                .collect();
            if new_contexts.is_empty() {
                return;
            }

            let referenced_clusters: std::collections::HashSet<&str> = new_contexts
                .iter()
                .filter_map(|ctx| ctx.context.as_ref().map(|inner| inner.cluster.as_str()))
                .collect();
            let referenced_users: std::collections::HashSet<&str> = new_contexts
                .iter()
                .filter_map(|ctx| {
                    ctx.context
                        .as_ref()
                        .and_then(|inner| inner.user.as_deref())
                })
                .collect();

            let mut cluster_remap = std::collections::HashMap::new();
            for mut cl in new_config.clusters {
                if !referenced_clusters.contains(cl.name.as_str()) {
                    continue;
                }
                if let Some(existing) = current.clusters.iter().find(|c| c.name == cl.name) {
                    if serde_json::to_value(&existing.cluster).ok()
                        == serde_json::to_value(&cl.cluster).ok()
                    {
                        continue;
                    }
                    let old_name = cl.name.clone();
                    let mut suffix = 2usize;
                    let new_name = loop {
                        let candidate = format!("{old_name}--{suffix}");
                        if !current.clusters.iter().any(|c| c.name == candidate) {
                            break candidate;
                        }
                        suffix += 1;
                    };
                    cl.name = new_name.clone();
                    cluster_remap.insert(old_name, new_name);
                }
                current.clusters.push(cl);
            }

            let mut user_remap = std::collections::HashMap::new();
            for mut user in new_config.auth_infos {
                if !referenced_users.contains(user.name.as_str()) {
                    continue;
                }
                if let Some(existing) = current.auth_infos.iter().find(|u| u.name == user.name) {
                    if serde_json::to_value(&existing.auth_info).ok()
                        == serde_json::to_value(&user.auth_info).ok()
                    {
                        continue;
                    }
                    let old_name = user.name.clone();
                    let mut suffix = 2usize;
                    let new_name = loop {
                        let candidate = format!("{old_name}--{suffix}");
                        if !current.auth_infos.iter().any(|u| u.name == candidate) {
                            break candidate;
                        }
                        suffix += 1;
                    };
                    user.name = new_name.clone();
                    user_remap.insert(old_name, new_name);
                }
                current.auth_infos.push(user);
            }

            for mut ctx in new_contexts {
                if let Some(ref mut inner) = ctx.context {
                    if let Some(renamed) = cluster_remap.get(&inner.cluster) {
                        inner.cluster = renamed.clone();
                    }
                    if let Some(ref user) = inner.user
                        && let Some(renamed) = user_remap.get(user)
                    {
                        inner.user = Some(renamed.clone());
                    }
                }
                target_sources
                    .entry(ctx.name.clone())
                    .or_insert_with(|| source.clone());
                current.contexts.push(ctx);
            }
        } else {
            for ctx in &new_config.contexts {
                target_sources
                    .entry(ctx.name.clone())
                    .or_insert_with(|| source.clone());
            }
            *target = Some(new_config);
        }
    }

    /// Read a kubeconfig from `file_path` and merge its contexts, clusters, and auth_infos into `self.kubeconfig`.
    /// Does not auto-switch context and does not modify persistent configuration.
    pub fn merge_kubeconfig_from_path(&mut self, file_path: &str) -> Result<(), String> {
        let path = std::path::Path::new(file_path);
        if !path.exists() {
            return Err("Provided kubeconfig path does not exist".to_string());
        }
        if !path.is_file() {
            return Err("Provided kubeconfig path is not a file".to_string());
        }

        let new_config = Kubeconfig::read_from(file_path)
            .map_err(|e| format!("Failed to read custom kubeconfig: {}", e))?;
        let source = Self::classify_kubeconfig_path(file_path);
        Self::merge_single_kubeconfig(
            &mut self.kubeconfig,
            &mut self.context_sources,
            new_config,
            source,
        );

        Ok(())
    }

    pub fn add_kubeconfig_file_without_switch(&mut self, file_path: &str) -> Result<(), String> {
        self.merge_kubeconfig_from_path(file_path)?;

        if let Err(e) = self.config.add_kubeconfig_path(file_path) {
            tracing::warn!(path = %file_path, error = %e, "Failed to persist kubeconfig path");
        }

        Ok(())
    }

    pub async fn add_kubeconfig_file(&mut self, file_path: &str) -> Result<(), String> {
        self.add_kubeconfig_file_without_switch(file_path)?;

        // Try to switch to the new config's current context if none is active
        if self.active_context.is_none() {
            let next_ctx = if let Some(ref config) = self.kubeconfig {
                config.current_context.clone().or_else(|| config.contexts.first().map(|c| c.name.clone()))
            } else {
                None
            };
            if let Some(ctx) = next_ctx {
                let _ = self.switch_context(&ctx).await;
            }
        }

        Ok(())
    }

    /// Validates raw kubeconfig YAML content, persists it to ~/.orbit/kubeconfigs/,
    /// Returns a healthy pooled `kube::Client` for `cluster_id` (active or background).
    pub fn active_client_for_context(&self, cluster_id: &str) -> Option<Client> {
        self.connections
            .get(cluster_id)
            .filter(|conn| conn.healthy)
            .map(|conn| conn.client.clone())
    }

    pub fn add_kubeconfig_content_without_switch(&mut self, content: &str) -> Result<String, String> {
        // Validate YAML syntax and Kubeconfig schema
        Kubeconfig::from_yaml(content)
            .map_err(|e| format!("Invalid kubeconfig content: {}", e))?;

        let config_dir = OrbitConfig::config_dir()
            .ok_or_else(|| "Could not determine user config directory".to_string())?;
        let kubeconfigs_dir = config_dir.join("kubeconfigs");
        if !kubeconfigs_dir.exists() {
            std::fs::create_dir_all(&kubeconfigs_dir)
                .map_err(|e| format!("Failed to create kubeconfigs directory: {}", e))?;
        }

        let file_name = format!("orbit_cluster_{}.yaml", uuid::Uuid::new_v4());
        let file_path = kubeconfigs_dir.join(file_name);
        let file_path_str = file_path.to_string_lossy().to_string();

        std::fs::write(&file_path, content)
            .map_err(|e| format!("Failed to write kubeconfig file: {}", e))?;

        self.add_kubeconfig_file_without_switch(&file_path_str)?;

        Ok(file_path_str)
    }

    pub async fn add_kubeconfig_content(&mut self, content: &str) -> Result<String, String> {
        let file_path_str = self.add_kubeconfig_content_without_switch(content)?;

        if self.active_context.is_none() {
            let next_ctx = self.kubeconfig.as_ref().and_then(|config| {
                config
                    .current_context
                    .clone()
                    .or_else(|| config.contexts.first().map(|c| c.name.clone()))
            });
            if let Some(ctx) = next_ctx {
                let _ = self.switch_context(&ctx).await;
            }
        }

        Ok(file_path_str)
    }

    pub async fn register_kubeconfig(
        &mut self,
        request: AddClusterRequest,
    ) -> Result<AddClusterOutcome, String> {
        let mut selected = Vec::new();
        for ctx in request.selected_contexts {
            let trimmed = ctx.trim().to_string();
            if !trimmed.is_empty() && !selected.contains(&trimmed) {
                selected.push(trimmed);
            }
        }
        if selected.is_empty() {
            return Err("At least one context must be selected".to_string());
        }

        let raw_yaml = match &request.source {
            AddClusterSource::FilePath(path) => std::fs::read_to_string(path)
                .map_err(|e| format!("Failed to read kubeconfig file '{path}': {e}"))?,
            AddClusterSource::YamlContent(yaml) => yaml.clone(),
        };

        let discovered = parse_kubeconfig_contexts(&raw_yaml)?;
        for sel in &selected {
            if !discovered.iter().any(|d| d.name == *sel) {
                return Err(format!("Context '{sel}' not found in kubeconfig"));
            }
        }

        if let Some(ref existing) = self.kubeconfig {
            for sel in &selected {
                if existing.contexts.iter().any(|c| c.name == *sel) {
                    return Err(format!("Context '{sel}' already exists in Orbit"));
                }
            }
        }

        match &request.source {
            AddClusterSource::FilePath(path) if selected.len() == discovered.len() => {
                self.add_kubeconfig_file_without_switch(path)?;
            }
            _ => {
                let filtered_yaml = filter_kubeconfig_yaml(&raw_yaml, &selected)?;
                self.add_kubeconfig_content_without_switch(&filtered_yaml)?;
            }
        }

        if let Some(customization) = request.customization {
            self.config
                .set_cluster_customization(&selected[0], customization);
            if let Err(e) = self.config.save() {
                tracing::warn!(error = %e, "Failed to save cluster customization");
            }
        }

        let (switch_outcome, profile) = if request.switch_context {
            let outcome = match self.switch_context_with_status(&selected[0]).await {
                Ok(outcome) => outcome,
                Err(err) => ClusterSwitchOutcome {
                    context_name: selected[0].clone(),
                    healthy: false,
                    k8s_version: None,
                    error_message: Some(err),
                },
            };
            let profile = Some(self.get_user_profile());
            (Some(outcome), profile)
        } else {
            (None, None)
        };

        Ok(AddClusterOutcome {
            added_contexts: selected,
            clusters: self.get_clusters(),
            switch_outcome,
            profile,
        })
    }

    pub fn get_cluster_edit_details(&self, cluster_id: &str) -> Result<ClusterEditDetails, String> {
        let config = self
            .kubeconfig
            .as_ref()
            .ok_or_else(|| "No kubeconfig loaded".to_string())?;
        let source = self
            .context_sources
            .get(cluster_id)
            .cloned()
            .unwrap_or(ClusterConfigSource::External { file_path: None });
        extract_cluster_edit_details(config, cluster_id, source)
    }

    fn write_file_atomic(file_path: &str, content: &str) -> Result<(), String> {
        let target = std::path::Path::new(file_path);
        let mut tmp_os = target.as_os_str().to_os_string();
        tmp_os.push(".tmp");
        let tmp_path = std::path::PathBuf::from(tmp_os);

        std::fs::write(&tmp_path, content)
            .map_err(|e| format!("Failed to write temporary kubeconfig '{file_path}': {e}"))?;
        if let Err(e) = std::fs::rename(&tmp_path, target) {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(format!("Failed to replace kubeconfig '{file_path}': {e}"));
        }
        Ok(())
    }

    pub async fn update_cluster(
        &mut self,
        request: UpdateClusterRequest,
    ) -> Result<UpdateClusterOutcome, String> {
        let exists = self
            .kubeconfig
            .as_ref()
            .is_some_and(|cfg| cfg.contexts.iter().any(|c| c.name == request.cluster_id));
        if !exists {
            return Err(format!("Context '{}' not found in kubeconfig", request.cluster_id));
        }

        let mut kubeconfig_changed = false;
        if let Some(ref patch) = request.connection_patch {
            let source = self
                .context_sources
                .get(&request.cluster_id)
                .cloned()
                .unwrap_or(ClusterConfigSource::External { file_path: None });
            match source {
                ClusterConfigSource::OrbitManaged { file_path } => {
                    let raw_yaml = std::fs::read_to_string(&file_path)
                        .map_err(|e| format!("Failed to read kubeconfig '{file_path}': {e}"))?;
                    let patched_yaml =
                        patch_kubeconfig_context_yaml(&raw_yaml, &request.cluster_id, patch)?;
                    Self::write_file_atomic(&file_path, &patched_yaml)?;
                    kubeconfig_changed = true;
                }
                ClusterConfigSource::External { .. } => {
                    return Err(
                        "Cannot modify connection settings for an external kubeconfig. Edit the external file directly."
                            .to_string(),
                    );
                }
            }
        }

        self.config
            .set_cluster_customization(&request.cluster_id, request.customization);
        self.config
            .save()
            .map_err(|e| format!("Failed to save cluster customization: {e}"))?;

        if kubeconfig_changed {
            self.reload_kubeconfigs();
        }

        let is_active = self.active_context.as_deref() == Some(request.cluster_id.as_str());
        let (reconnected, switch_outcome, profile) = if kubeconfig_changed && is_active {
            let outcome = match self.switch_context_with_status(&request.cluster_id).await {
                Ok(outcome) => outcome,
                Err(err) => {
                    self.cancel_cluster_port_forwards_sync(&request.cluster_id);
                    self.connections.remove(&request.cluster_id);
                    ClusterSwitchOutcome {
                        context_name: request.cluster_id.clone(),
                        healthy: false,
                        k8s_version: None,
                        error_message: Some(err),
                    }
                }
            };
            (true, Some(outcome), Some(self.get_user_profile()))
        } else {
            let profile = is_active.then(|| self.get_user_profile());
            (false, None, profile)
        };

        Ok(UpdateClusterOutcome {
            cluster_id: request.cluster_id,
            clusters: self.get_clusters(),
            reconnected,
            switch_outcome,
            profile,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_merge_kubeconfig_nonexistent_file() {
        let mut manager = KubeManager::new_empty(OrbitConfig::default());

        let result = manager.merge_kubeconfig_from_path("/nonexistent/path/to/kubeconfig");
        assert!(result.is_err());
        assert_eq!(result.unwrap_err(), "Provided kubeconfig path does not exist");
    }

    #[test]
    fn test_merge_kubeconfig_from_temp_file() {
        let mut manager = KubeManager::new_empty(OrbitConfig::default());

        let temp_dir = std::env::temp_dir();
        let file_path = temp_dir.join("orbit_test_kubeconfig.yaml");
        let sample_yaml = r#"
apiVersion: v1
clusters:
- cluster:
    server: https://127.0.0.1:6443
  name: test-cluster
contexts:
- context:
    cluster: test-cluster
    user: test-user
  name: test-context
current-context: test-context
kind: Config
preferences: {}
users:
- name: test-user
  user: {}
"#;
        std::fs::write(&file_path, sample_yaml).unwrap();

        let result = manager.merge_kubeconfig_from_path(file_path.to_str().unwrap());
        assert!(result.is_ok());

        let clusters = manager.get_clusters();
        assert_eq!(clusters.len(), 1);
        assert_eq!(clusters[0].name, "test-context");
        assert_eq!(clusters[0].server_url, Some("https://127.0.0.1:6443".to_string()));

        // Verify custom metadata enrichment
        manager.config.set_cluster_customization("test-context", crate::kubernetes::models::ClusterCustomization {
            alias: Some("My Friendly Cluster".to_string()),
            tags: vec!["production".to_string()],
            color: Some("#ef4444".to_string()),
            description: Some("Production node".to_string()),
            safe_mode: true,
        });
        let enriched = manager.get_clusters();
        assert_eq!(enriched[0].alias, Some("My Friendly Cluster".to_string()));
        assert_eq!(enriched[0].tags, vec!["production".to_string()]);
        assert_eq!(enriched[0].color, Some("#ef4444".to_string()));
        assert_eq!(enriched[0].description, Some("Production node".to_string()));
        assert_eq!(enriched[0].server_url, Some("https://127.0.0.1:6443".to_string()));
        assert!(enriched[0].safe_mode);

        let _ = std::fs::remove_file(file_path);
    }

    #[tokio::test]
    async fn test_add_kubeconfig_content_creates_managed_file_and_merges() {
        let _guard = crate::config::TestConfigDirGuard::new("managed_kubeconfig");
        let mut manager = KubeManager::new_empty(OrbitConfig::load());

        let sample_yaml = r#"
apiVersion: v1
clusters:
- cluster:
    server: https://10.0.0.1:6443
  name: pasted-cluster
contexts:
- context:
    cluster: pasted-cluster
    user: pasted-user
  name: pasted-context
current-context: pasted-context
kind: Config
preferences: {}
users:
- name: pasted-user
  user: {}
"#;

        let result = manager.add_kubeconfig_content(sample_yaml).await;
        assert!(result.is_ok(), "add_kubeconfig_content should succeed: {:?}", result.err());
        let saved_path = result.unwrap();
        assert!(std::path::Path::new(&saved_path).exists());
        assert!(saved_path.contains("kubeconfigs"));

        let clusters = manager.get_clusters();
        assert_eq!(clusters.len(), 1);
        assert_eq!(clusters[0].name, "pasted-context");
        assert_eq!(clusters[0].server_url, Some("https://10.0.0.1:6443".to_string()));

        // Check it was added to customKubeconfigPaths
        let persisted_paths = manager.config.custom_kubeconfig_paths();
        assert!(persisted_paths.iter().any(|p| p.contains("orbit_cluster_")));
    }

    #[tokio::test]
    async fn test_register_kubeconfig_yaml_persists_customization_and_respects_switch_flag() {
        let _guard = crate::config::TestConfigDirGuard::new("register_yaml_no_switch");
        let mut manager = KubeManager::new_empty(OrbitConfig::load());

        let yaml = r#"
apiVersion: v1
kind: Config
current-context: ctx-a
clusters:
  - name: cl-a
    cluster:
      server: https://10.0.0.10:6443
  - name: cl-b
    cluster:
      server: https://10.0.0.11:6443
contexts:
  - name: ctx-a
    context:
      cluster: cl-a
      user: u-a
  - name: ctx-b
    context:
      cluster: cl-b
      user: u-b
users:
  - name: u-a
    user:
      token: tok-a
  - name: u-b
    user:
      token: tok-b
"#;

        let req = AddClusterRequest {
            source: AddClusterSource::YamlContent(yaml.to_string()),
            selected_contexts: vec!["ctx-b".to_string()],
            customization: Some(crate::kubernetes::models::ClusterCustomization {
                alias: Some("Staging B".to_string()),
                tags: vec!["staging".to_string()],
                color: Some("#3b82f6".to_string()),
                description: None,
                safe_mode: false,
            }),
            switch_context: false,
        };

        let outcome = manager
            .register_kubeconfig(req)
            .await
            .expect("register_kubeconfig should succeed");

        assert_eq!(outcome.added_contexts, vec!["ctx-b".to_string()]);
        assert!(outcome.switch_outcome.is_none());
        assert!(manager.active_context.is_none(), "must not switch when switch_context == false");
        assert_eq!(outcome.clusters.len(), 1);
        assert_eq!(outcome.clusters[0].name, "ctx-b");
        assert_eq!(outcome.clusters[0].alias.as_deref(), Some("Staging B"));
        assert_eq!(outcome.clusters[0].tags, vec!["staging".to_string()]);
        assert_eq!(outcome.clusters[0].color.as_deref(), Some("#3b82f6"));
        assert!(
            manager
                .config
                .custom_kubeconfig_paths()
                .iter()
                .any(|p| p.contains("orbit_cluster_"))
        );
        assert!(manager.config.cluster_customizations().contains_key("ctx-b"));
    }

    #[tokio::test]
    async fn test_register_kubeconfig_rejects_duplicate_context_without_mutating_state() {
        let _guard = crate::config::TestConfigDirGuard::new("register_duplicate");
        let mut manager = KubeManager::new_empty(OrbitConfig::load());

        let yaml = r#"
apiVersion: v1
kind: Config
clusters:
  - name: cl-dup
    cluster:
      server: https://10.0.0.20:6443
contexts:
  - name: dup-ctx
    context:
      cluster: cl-dup
      user: u-dup
users:
  - name: u-dup
    user:
      token: tok
"#;

        manager
            .register_kubeconfig(AddClusterRequest {
                source: AddClusterSource::YamlContent(yaml.to_string()),
                selected_contexts: vec!["dup-ctx".to_string()],
                customization: None,
                switch_context: false,
            })
            .await
            .expect("first registration should succeed");

        let count_before = manager.get_clusters().len();
        let paths_before = manager.config.custom_kubeconfig_paths().len();

        let err = manager
            .register_kubeconfig(AddClusterRequest {
                source: AddClusterSource::YamlContent(yaml.to_string()),
                selected_contexts: vec!["dup-ctx".to_string()],
                customization: None,
                switch_context: false,
            })
            .await
            .unwrap_err();

        assert!(err.contains("already exists"), "got: {err}");
        assert_eq!(manager.get_clusters().len(), count_before);
        assert_eq!(manager.config.custom_kubeconfig_paths().len(), paths_before);
    }

    #[tokio::test]
    async fn test_register_kubeconfig_missing_file_returns_clear_error() {
        let _guard = crate::config::TestConfigDirGuard::new("register_missing_file");
        let mut manager = KubeManager::new_empty(OrbitConfig::load());

        let err = manager
            .register_kubeconfig(AddClusterRequest {
                source: AddClusterSource::FilePath("/nonexistent/orbit-missing-kubeconfig.yaml".to_string()),
                selected_contexts: vec!["ctx".to_string()],
                customization: None,
                switch_context: false,
            })
            .await
            .unwrap_err();

        assert!(err.contains("Failed to read"), "got: {err}");
    }

    #[tokio::test]
    async fn test_register_kubeconfig_unreachable_endpoint_registers_cluster_and_surfaces_unhealthy_outcome() {
        let _guard = crate::config::TestConfigDirGuard::new("register_unreachable");
        let mut manager = KubeManager::new_empty(OrbitConfig::load());

        let yaml = r#"
apiVersion: v1
kind: Config
clusters:
  - name: unreachable-cl
    cluster:
      server: http://127.0.0.1:1
contexts:
  - name: unreachable-ctx
    context:
      cluster: unreachable-cl
      user: u
users:
  - name: u
    user:
      token: tok
"#;

        let outcome = manager
            .register_kubeconfig(AddClusterRequest {
                source: AddClusterSource::YamlContent(yaml.to_string()),
                selected_contexts: vec!["unreachable-ctx".to_string()],
                customization: None,
                switch_context: true,
            })
            .await
            .expect("registration should succeed even when endpoint is unreachable");

        assert_eq!(outcome.added_contexts, vec!["unreachable-ctx".to_string()]);
        let switch = outcome.switch_outcome.expect("switch_outcome should be present");
        assert!(!switch.healthy);
        assert!(switch.error_message.as_deref().is_some_and(|m| !m.is_empty()));
    }

    #[tokio::test]
    async fn test_context_source_classifies_orbit_managed_vs_external_kubeconfigs() {
        let _guard = crate::config::TestConfigDirGuard::new("context_source_classification");
        let mut manager = KubeManager::new_empty(OrbitConfig::load());

        let managed_yaml = r#"
apiVersion: v1
kind: Config
clusters:
  - name: m-cl
    cluster:
      server: https://10.0.1.1:6443
contexts:
  - name: managed-ctx
    context:
      cluster: m-cl
      user: m-u
users:
  - name: m-u
    user:
      token: m-tok
"#;
        manager
            .add_kubeconfig_content_without_switch(managed_yaml)
            .expect("managed kubeconfig should be added");

        let external_path = std::env::temp_dir().join("orbit_external_source_test.yaml");
        let external_yaml = r#"
apiVersion: v1
kind: Config
clusters:
  - name: e-cl
    cluster:
      server: https://10.0.2.1:6443
contexts:
  - name: external-ctx
    context:
      cluster: e-cl
      user: e-u
users:
  - name: e-u
    user:
      token: e-tok
"#;
        std::fs::write(&external_path, external_yaml).unwrap();
        manager
            .merge_kubeconfig_from_path(external_path.to_str().unwrap())
            .expect("external kubeconfig should merge");

        let managed_details = manager
            .get_cluster_edit_details("managed-ctx")
            .expect("managed details");
        assert!(matches!(
            managed_details.source,
            ClusterConfigSource::OrbitManaged { .. }
        ));
        assert!(managed_details.has_token);

        let external_details = manager
            .get_cluster_edit_details("external-ctx")
            .expect("external details");
        assert!(matches!(
            external_details.source,
            ClusterConfigSource::External { .. }
        ));

        let _ = std::fs::remove_file(external_path);
    }

    #[tokio::test]
    async fn test_update_cluster_updates_customization_for_external_and_rejects_connection_patch() {
        let _guard = crate::config::TestConfigDirGuard::new("update_external_cluster");
        let mut manager = KubeManager::new_empty(OrbitConfig::load());

        let external_path = std::env::temp_dir().join("orbit_external_update_test.yaml");
        let external_yaml = r#"
apiVersion: v1
kind: Config
clusters:
  - name: ext-cl
    cluster:
      server: https://10.0.3.1:6443
contexts:
  - name: ext-ctx
    context:
      cluster: ext-cl
      user: ext-u
users:
  - name: ext-u
    user:
      token: ext-tok
"#;
        std::fs::write(&external_path, external_yaml).unwrap();
        manager
            .merge_kubeconfig_from_path(external_path.to_str().unwrap())
            .expect("merge external");

        let ok_outcome = manager
            .update_cluster(UpdateClusterRequest {
                cluster_id: "ext-ctx".to_string(),
                customization: crate::kubernetes::models::ClusterCustomization {
                    alias: Some("External Prod".to_string()),
                    tags: vec!["prod".to_string()],
                    color: Some("#f43f5e".to_string()),
                    description: Some("Owned by infra".to_string()),
                    safe_mode: true,
                },
                connection_patch: None,
            })
            .await
            .expect("metadata update for external should succeed");
        assert!(!ok_outcome.reconnected);
        let updated = ok_outcome
            .clusters
            .iter()
            .find(|c| c.id == "ext-ctx")
            .expect("ext-ctx present");
        assert_eq!(updated.alias.as_deref(), Some("External Prod"));
        assert_eq!(updated.tags, vec!["prod".to_string()]);
        assert_eq!(updated.color.as_deref(), Some("#f43f5e"));
        assert_eq!(updated.description.as_deref(), Some("Owned by infra"));
        assert!(updated.safe_mode);

        let err = manager
            .update_cluster(UpdateClusterRequest {
                cluster_id: "ext-ctx".to_string(),
                customization: crate::kubernetes::models::ClusterCustomization::default(),
                connection_patch: Some(crate::kubernetes::kubeconfig_import::ClusterConnectionPatch {
                    server_url: Some("https://evil.example.com".to_string()),
                    ..Default::default()
                }),
            })
            .await
            .unwrap_err();
        assert!(err.to_lowercase().contains("external"), "got: {err}");
        let on_disk = std::fs::read_to_string(&external_path).unwrap();
        assert!(on_disk.contains("https://10.0.3.1:6443"));

        let _ = std::fs::remove_file(external_path);
    }

    #[tokio::test]
    async fn test_update_cluster_updates_orbit_managed_kubeconfig_atomically_and_reloads() {
        let _guard = crate::config::TestConfigDirGuard::new("update_managed_cluster");
        let mut manager = KubeManager::new_empty(OrbitConfig::load());

        let yaml = r#"
apiVersion: v1
kind: Config
clusters:
  - name: m-cl
    cluster:
      server: https://10.0.4.1:6443
contexts:
  - name: m-ctx
    context:
      cluster: m-cl
      user: m-u
users:
  - name: m-u
    user:
      token: old-tok
"#;
        let file_path = manager
            .add_kubeconfig_content_without_switch(yaml)
            .expect("managed kubeconfig added");

        let outcome = manager
            .update_cluster(UpdateClusterRequest {
                cluster_id: "m-ctx".to_string(),
                customization: crate::kubernetes::models::ClusterCustomization {
                    alias: Some("Managed Staging".to_string()),
                    tags: vec!["staging".to_string()],
                    color: Some("#10b981".to_string()),
                    description: None,
                    safe_mode: false,
                },
                connection_patch: Some(crate::kubernetes::kubeconfig_import::ClusterConnectionPatch {
                    server_url: Some("https://10.0.4.2:6443".to_string()),
                    auth_type: Some(crate::kubernetes::kubeconfig_import::ManualAuthType::Token),
                    token: Some("new-tok".to_string()),
                    ..Default::default()
                }),
            })
            .await
            .expect("managed update should succeed");

        assert!(!outcome.reconnected);
        let updated = outcome
            .clusters
            .iter()
            .find(|c| c.id == "m-ctx")
            .expect("m-ctx present");
        assert_eq!(updated.server_url.as_deref(), Some("https://10.0.4.2:6443"));
        assert_eq!(updated.alias.as_deref(), Some("Managed Staging"));
        assert_eq!(updated.tags, vec!["staging".to_string()]);

        let on_disk = std::fs::read_to_string(&file_path).unwrap();
        assert!(on_disk.contains("https://10.0.4.2:6443"));
        assert!(on_disk.contains("new-tok"));
    }

    #[test]
    fn test_get_user_profile_default() {
        let manager = KubeManager::new_empty(OrbitConfig::default());

        let profile = manager.get_user_profile();
        assert_eq!(profile.active_context, None);
        assert_eq!(profile.user_name, None);
        assert_eq!(profile.auth_type, "None");
        assert_eq!(profile.cluster_name, None);
        assert_eq!(profile.server_url, None);
    }

    #[test]
    fn test_resolve_proxy_uri() {
        let disabled_cfg = serde_json::json!({
            "enabled": false,
            "httpProxy": "http://127.0.0.1:8080",
            "httpsProxy": "http://127.0.0.1:8443",
            "noProxy": ""
        });
        assert_eq!(KubeManager::resolve_proxy_uri(&disabled_cfg), None);

        let enabled_https = serde_json::json!({
            "enabled": true,
            "httpProxy": "http://127.0.0.1:8080",
            "httpsProxy": "http://proxy.corp.internal:8443",
            "noProxy": ""
        });
        let uri = KubeManager::resolve_proxy_uri(&enabled_https).expect("Should resolve URI");
        assert_eq!(uri.to_string(), "http://proxy.corp.internal:8443/");

        let enabled_http_fallback = serde_json::json!({
            "enabled": true,
            "httpProxy": "http://proxy.corp.internal:8080",
            "httpsProxy": "",
            "noProxy": ""
        });
        let uri = KubeManager::resolve_proxy_uri(&enabled_http_fallback).expect("Should resolve HTTP fallback");
        assert_eq!(uri.to_string(), "http://proxy.corp.internal:8080/");

        let invalid_uri = serde_json::json!({
            "enabled": true,
            "httpProxy": "not a uri",
            "httpsProxy": "",
            "noProxy": ""
        });
        assert_eq!(KubeManager::resolve_proxy_uri(&invalid_uri), None);
    }

    #[test]
    fn test_should_bypass_proxy() {
        let no_proxy = "localhost, 127.0.0.1, .cluster.local, internal";
        assert!(KubeManager::should_bypass_proxy(no_proxy, "localhost"));
        assert!(KubeManager::should_bypass_proxy(no_proxy, "127.0.0.1"));
        assert!(KubeManager::should_bypass_proxy(no_proxy, "cluster.local"));
        assert!(KubeManager::should_bypass_proxy(no_proxy, "minikube.cluster.local"));
        assert!(KubeManager::should_bypass_proxy(no_proxy, "api.internal"));
        assert!(!KubeManager::should_bypass_proxy(no_proxy, "example.com"));
        assert!(!KubeManager::should_bypass_proxy(no_proxy, "10.0.0.1"));

        // Wildcard support
        assert!(KubeManager::should_bypass_proxy("*", "anyhost.org"));
        assert!(!KubeManager::should_bypass_proxy("", "localhost"));
    }

    #[test]
    fn test_resolve_proxy_uri_for_cluster() {
        let proxy_cfg = serde_json::json!({
            "enabled": true,
            "httpProxy": "http://proxy.corp.internal:8080",
            "httpsProxy": "http://proxy.corp.internal:8443",
            "noProxy": "localhost,127.0.0.1,.cluster.local"
        });

        let local_cluster: Uri = "https://127.0.0.1:6443".parse().expect("valid uri");
        assert_eq!(KubeManager::resolve_proxy_uri_for_cluster(&proxy_cfg, &local_cluster), None);

        let k8s_local: Uri = "https://minikube.cluster.local:8443".parse().expect("valid uri");
        assert_eq!(KubeManager::resolve_proxy_uri_for_cluster(&proxy_cfg, &k8s_local), None);

        let remote_cluster: Uri = "https://k8s.cloud.provider.com:6443".parse().expect("valid uri");
        let resolved = KubeManager::resolve_proxy_uri_for_cluster(&proxy_cfg, &remote_cluster)
            .expect("should route remote cluster through proxy");
        assert_eq!(resolved.to_string(), "http://proxy.corp.internal:8443/");
    }

    fn sample_kubeconfig_with_contexts(contexts: &[(&str, &str)]) -> Kubeconfig {
        let mut yaml = String::from("apiVersion: v1\nkind: Config\nclusters:\n");
        for (idx, (_, server)) in contexts.iter().enumerate() {
            yaml.push_str(&format!(
                "- name: cluster-{idx}\n  cluster:\n    server: {server}\n"
            ));
        }
        yaml.push_str("contexts:\n");
        for (idx, (ctx_name, _)) in contexts.iter().enumerate() {
            yaml.push_str(&format!(
                "- name: {ctx_name}\n  context:\n    cluster: cluster-{idx}\n    user: user-{idx}\n"
            ));
        }
        yaml.push_str("users:\n");
        for (idx, _) in contexts.iter().enumerate() {
            yaml.push_str(&format!("- name: user-{idx}\n  user: {{}}\n"));
        }
        Kubeconfig::from_yaml(&yaml).expect("valid sample kubeconfig")
    }

    #[test]
    fn test_new_from_kubeconfig_loads_contexts_disconnected() {
        let kc = sample_kubeconfig_with_contexts(&[
            ("dev-ctx", "https://127.0.0.1:6443"),
            ("prod-ctx", "https://10.0.0.10:6443"),
        ]);
        let manager = KubeManager::new_from_kubeconfig(Some(kc), OrbitConfig::default());

        let clusters = manager.get_clusters();
        assert_eq!(clusters.len(), 2);
        assert!(manager.active_context.is_none());
        assert!(!manager.is_cluster_connected("dev-ctx"));
        assert!(clusters.iter().all(|c| c.status == "offline"));
        assert_eq!(clusters[0].name, "dev-ctx");
        assert_eq!(clusters[1].name, "prod-ctx");
    }

    #[tokio::test]
    async fn test_switch_context_with_status_missing_context_returns_clear_error() {
        let kc = sample_kubeconfig_with_contexts(&[("dev-ctx", "http://127.0.0.1:1")]);
        let mut manager = KubeManager::new_from_kubeconfig(Some(kc), OrbitConfig::default());

        let result = manager.switch_context_with_status("nonexistent").await;
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(
            err.to_lowercase().contains("not found"),
            "Expected 'not found' in error: {err}"
        );
        assert!(manager.active_context.is_none());
    }

    #[tokio::test]
    async fn test_switch_context_with_status_unreachable_cluster_preserves_error_message() {
        let kc = sample_kubeconfig_with_contexts(&[("unreachable-ctx", "http://127.0.0.1:1")]);
        let mut manager = KubeManager::new_from_kubeconfig(Some(kc), OrbitConfig::default());

        let outcome = manager
            .switch_context_with_status("unreachable-ctx")
            .await
            .expect("switch_context_with_status should return Ok(outcome) for unreachable cluster");

        assert_eq!(outcome.context_name, "unreachable-ctx");
        assert!(!outcome.healthy);
        assert!(outcome.k8s_version.is_none());
        let msg = outcome
            .error_message
            .as_deref()
            .expect("Expected diagnostic error_message");
        assert!(!msg.trim().is_empty());
        assert_eq!(manager.active_context.as_deref(), Some("unreachable-ctx"));
        assert!(!manager.is_cluster_connected("unreachable-ctx"));
    }

    #[tokio::test]
    async fn test_reconnect_active_cluster_requires_active_context() {
        let mut manager = KubeManager::new_from_kubeconfig(None, OrbitConfig::default());
        let result = manager.reconnect_active_cluster().await;
        assert_eq!(result, Err("No active cluster selected".to_string()));
    }

    #[tokio::test]
    async fn test_disconnect_active_cluster_cancels_tasks_clears_state_and_allows_reconnect() {
        let kc = sample_kubeconfig_with_contexts(&[("dev-ctx", "http://127.0.0.1:1")]);
        let mut manager = KubeManager::new_from_kubeconfig(Some(kc), OrbitConfig::default());

        let switch_outcome = manager
            .switch_context_with_status("dev-ctx")
            .await
            .expect("switch should return Ok");
        assert_eq!(switch_outcome.context_name, "dev-ctx");
        assert_eq!(manager.active_context.as_deref(), Some("dev-ctx"));
        assert!(manager.connections.contains_key("dev-ctx"));

        let (pf_tx, pf_rx) = tokio::sync::oneshot::channel();
        let pf_handle = tokio::spawn(async move {
            let _ = pf_rx.await;
            std::future::pending::<()>().await;
        });
        manager
            .port_forward_cancel
            .entry("dev-ctx".to_string())
            .or_default()
            .insert("pf-1".to_string(), (pf_tx, pf_handle));

        let outcome = manager.disconnect_active_cluster();
        assert_eq!(
            outcome,
            ClusterDisconnectOutcome {
                previous_context: Some("dev-ctx".to_string()),
                next_active_context: None,
            }
        );

        assert!(manager.port_forward_cancel.is_empty());
        assert!(manager.active_context.is_none());
        assert!(manager.connections.is_empty());
        assert!(!manager.is_cluster_connected("dev-ctx"));
        assert!(manager.get_clusters().iter().all(|c| c.status == "offline"));

        let reconnect = manager
            .switch_context_with_status("dev-ctx")
            .await
            .expect("re-selecting context after disconnect should succeed");
        assert_eq!(reconnect.context_name, "dev-ctx");
        assert_eq!(manager.active_context.as_deref(), Some("dev-ctx"));
    }

    #[test]
    fn test_disconnect_active_cluster_is_idempotent_when_already_disconnected() {
        let kc = sample_kubeconfig_with_contexts(&[("dev-ctx", "http://127.0.0.1:1")]);
        let mut manager = KubeManager::new_from_kubeconfig(Some(kc), OrbitConfig::default());

        let first = manager.disconnect_active_cluster();
        assert_eq!(
            first,
            ClusterDisconnectOutcome {
                previous_context: None,
                next_active_context: None,
            }
        );
        let second = manager.disconnect_active_cluster();
        assert_eq!(
            second,
            ClusterDisconnectOutcome {
                previous_context: None,
                next_active_context: None,
            }
        );
        assert!(manager.active_context.is_none());
        assert!(manager.connections.is_empty());
    }

    #[test]
    fn test_active_client_for_context_returns_none_when_disconnected_or_mismatched() {
        let manager = KubeManager::new_empty(OrbitConfig::default());
        assert!(manager.active_client_for_context("any-ctx").is_none());
    }

    #[test]
    fn test_merge_kubeconfig_renames_colliding_cluster_and_user_definitions() {
        let write_kc = |name: &str, yaml: &str| {
            let path = std::env::temp_dir().join(format!(
                "orbit_kc_merge_{name}_{}.yaml",
                uuid::Uuid::new_v4()
            ));
            std::fs::write(&path, yaml).expect("write kubeconfig");
            path
        };

        let prod_yaml = r#"
apiVersion: v1
kind: Config
clusters:
- name: kubernetes
  cluster:
    server: https://prod.example.com:6443
contexts:
- name: prod
  context:
    cluster: kubernetes
    user: kubernetes-admin
users:
- name: kubernetes-admin
  user:
    token: prod-token
"#;
        let staging_yaml = r#"
apiVersion: v1
kind: Config
clusters:
- name: kubernetes
  cluster:
    server: https://staging.example.com:6443
contexts:
- name: staging
  context:
    cluster: kubernetes
    user: kubernetes-admin
users:
- name: kubernetes-admin
  user:
    token: staging-token
"#;
        let identical_yaml = r#"
apiVersion: v1
kind: Config
clusters:
- name: kubernetes
  cluster:
    server: https://prod.example.com:6443
contexts:
- name: prod-alias
  context:
    cluster: kubernetes
    user: kubernetes-admin
users:
- name: kubernetes-admin
  user:
    token: prod-token
"#;

        let staging_path = write_kc("staging", staging_yaml);
        let identical_path = write_kc("identical", identical_yaml);
        let prod_kc: Kubeconfig = serde_yaml_ng::from_str(prod_yaml).expect("parse prod kc");
        let mut manager = KubeManager::new_from_kubeconfig(Some(prod_kc), OrbitConfig::default());

        manager
            .merge_kubeconfig_from_path(&staging_path.to_string_lossy())
            .expect("merge staging");
        manager
            .merge_kubeconfig_from_path(&identical_path.to_string_lossy())
            .expect("merge identical");

        let clusters = manager.get_clusters();
        let prod = clusters.iter().find(|c| c.name == "prod").expect("prod");
        let staging = clusters
            .iter()
            .find(|c| c.name == "staging")
            .expect("staging");
        assert_eq!(
            prod.server_url.as_deref(),
            Some("https://prod.example.com:6443")
        );
        assert_eq!(
            staging.server_url.as_deref(),
            Some("https://staging.example.com:6443")
        );

        let kc = manager.kubeconfig.as_ref().expect("merged kubeconfig");
        assert_eq!(kc.clusters.len(), 2, "identical cluster must be reused");
        assert_eq!(kc.auth_infos.len(), 2, "identical user must be reused");

        let staging_ctx = kc
            .contexts
            .iter()
            .find(|c| c.name == "staging")
            .and_then(|c| c.context.as_ref())
            .expect("staging ctx");
        assert_eq!(staging_ctx.cluster, "kubernetes--2");
        assert_eq!(staging_ctx.user.as_deref(), Some("kubernetes-admin--2"));

        let prod_alias_ctx = kc
            .contexts
            .iter()
            .find(|c| c.name == "prod-alias")
            .and_then(|c| c.context.as_ref())
            .expect("prod-alias ctx");
        assert_eq!(prod_alias_ctx.cluster, "kubernetes");
        assert_eq!(prod_alias_ctx.user.as_deref(), Some("kubernetes-admin"));

        let _ = std::fs::remove_file(staging_path);
        let _ = std::fs::remove_file(identical_path);
    }
}

fn push_unique_normalized_path(paths: &mut Vec<String>, raw: &str) {
    let norm = OrbitConfig::normalize_path(raw);
    let is_duplicate = if cfg!(windows) {
        paths.iter().any(|p| p.eq_ignore_ascii_case(&norm))
    } else {
        paths.iter().any(|p| p == &norm)
    };
    if !is_duplicate {
        paths.push(norm);
    }
}

pub(crate) fn resolve_kubeconfig_paths_from_env(
    kubeconfig_env: Option<&std::ffi::OsStr>,
    home_dir: Option<&std::ffi::OsStr>,
    custom_paths: &[String],
) -> Vec<String> {
    let mut kubeconfig_paths = Vec::new();
    let env_entries: Vec<std::path::PathBuf> = kubeconfig_env
        .map(|val| {
            std::env::split_paths(val)
                .filter(|p| !p.as_os_str().is_empty() && !p.to_string_lossy().trim().is_empty())
                .collect()
        })
        .unwrap_or_default();

    if !env_entries.is_empty() {
        for entry in env_entries {
            if entry.exists() {
                push_unique_normalized_path(&mut kubeconfig_paths, &entry.to_string_lossy());
            }
        }
    } else if let Some(home) = home_dir {
        let default_path = std::path::PathBuf::from(home).join(".kube").join("config");
        if default_path.exists() {
            push_unique_normalized_path(&mut kubeconfig_paths, &default_path.to_string_lossy());
        }
    }

    for path in custom_paths {
        push_unique_normalized_path(&mut kubeconfig_paths, path);
    }

    kubeconfig_paths
}

#[cfg(test)]
#[path = "tests/manager_kubeconfig.rs"]
mod kubeconfig_tests;


