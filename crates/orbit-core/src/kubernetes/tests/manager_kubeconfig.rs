use super::*;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "orbit_kubeconfig_test_{label}_{}_{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).expect("create temp test dir");
        Self(dir)
    }

    fn write_file(&self, rel: &str, content: &str) -> PathBuf {
        let path = self.0.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create parent dirs");
        }
        std::fs::write(&path, content).expect("write temp file");
        path
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn env_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

struct KubeconfigEnvGuard(Option<OsString>);

impl KubeconfigEnvGuard {
    fn set(value: &OsString) -> Self {
        let prev = std::env::var_os("KUBECONFIG");
        // SAFETY: serialized by env_lock() in this test module.
        unsafe {
            std::env::set_var("KUBECONFIG", value);
        }
        Self(prev)
    }
}

impl Drop for KubeconfigEnvGuard {
    fn drop(&mut self) {
        // SAFETY: serialized by env_lock() in this test module.
        unsafe {
            match &self.0 {
                Some(prev) => std::env::set_var("KUBECONFIG", prev),
                None => std::env::remove_var("KUBECONFIG"),
            }
        }
    }
}

#[test]
fn test_resolve_kubeconfig_paths_prefers_single_env_over_default_home() {
    let tmp = TempDirGuard::new("single_env");
    let home_dir = tmp.0.join("home");
    let _default = tmp.write_file("home/.kube/config", "apiVersion: v1\n");
    let env_cfg = tmp.write_file("custom/a.yaml", "apiVersion: v1\n");

    let resolved = resolve_kubeconfig_paths_from_env(
        Some(env_cfg.as_os_str()),
        Some(home_dir.as_os_str()),
        &[],
    );

    assert_eq!(
        resolved,
        vec![OrbitConfig::normalize_path(&env_cfg.to_string_lossy())]
    );
}

#[test]
fn test_resolve_kubeconfig_paths_honors_multi_path_kubeconfig_in_order() {
    let tmp = TempDirGuard::new("multi_env");
    let home_dir = tmp.0.join("home");
    let _default = tmp.write_file("home/.kube/config", "apiVersion: v1\n");
    let cfg_a = tmp.write_file("custom/a.yaml", "apiVersion: v1\n");
    let cfg_b = tmp.write_file("custom/b.yaml", "apiVersion: v1\n");
    let joined = std::env::join_paths([&cfg_a, &cfg_b]).expect("join kubeconfig paths");

    let resolved = resolve_kubeconfig_paths_from_env(
        Some(joined.as_os_str()),
        Some(home_dir.as_os_str()),
        &[],
    );

    assert_eq!(
        resolved,
        vec![
            OrbitConfig::normalize_path(&cfg_a.to_string_lossy()),
            OrbitConfig::normalize_path(&cfg_b.to_string_lossy()),
        ]
    );
}

#[test]
fn test_resolve_kubeconfig_paths_skips_missing_env_entries_without_falling_back_to_default() {
    let tmp = TempDirGuard::new("missing_env");
    let home_dir = tmp.0.join("home");
    let _default = tmp.write_file("home/.kube/config", "apiVersion: v1\n");
    let cfg_a = tmp.write_file("custom/a.yaml", "apiVersion: v1\n");
    let cfg_b = tmp.write_file("custom/b.yaml", "apiVersion: v1\n");
    let missing = tmp.0.join("custom/does-not-exist.yaml");

    let mixed = std::env::join_paths([&cfg_a, &missing, &cfg_b]).expect("join mixed paths");
    let resolved_mixed = resolve_kubeconfig_paths_from_env(
        Some(mixed.as_os_str()),
        Some(home_dir.as_os_str()),
        &[],
    );
    assert_eq!(
        resolved_mixed,
        vec![
            OrbitConfig::normalize_path(&cfg_a.to_string_lossy()),
            OrbitConfig::normalize_path(&cfg_b.to_string_lossy()),
        ]
    );

    let resolved_missing_only = resolve_kubeconfig_paths_from_env(
        Some(missing.as_os_str()),
        Some(home_dir.as_os_str()),
        &[],
    );
    assert!(
        resolved_missing_only.is_empty(),
        "must not fall back to default ~/.kube/config when KUBECONFIG is set to missing path"
    );
}

#[test]
fn test_resolve_kubeconfig_paths_falls_back_to_default_when_env_unset_or_empty() {
    let tmp = TempDirGuard::new("fallback_default");
    let home_dir = tmp.0.join("home");
    let default = tmp.write_file("home/.kube/config", "apiVersion: v1\n");
    let expected = vec![OrbitConfig::normalize_path(&default.to_string_lossy())];

    assert_eq!(
        resolve_kubeconfig_paths_from_env(None, Some(home_dir.as_os_str()), &[]),
        expected
    );

    let empty = OsString::from("");
    assert_eq!(
        resolve_kubeconfig_paths_from_env(Some(&empty), Some(home_dir.as_os_str()), &[]),
        expected
    );

    let sep_only = OsString::from(if cfg!(windows) { ";;" } else { "::" });
    assert_eq!(
        resolve_kubeconfig_paths_from_env(Some(&sep_only), Some(home_dir.as_os_str()), &[]),
        expected
    );

    let whitespace = OsString::from("   ");
    assert_eq!(
        resolve_kubeconfig_paths_from_env(Some(&whitespace), Some(home_dir.as_os_str()), &[]),
        expected
    );
}

#[test]
fn test_resolve_kubeconfig_paths_appends_deduplicated_custom_paths() {
    let tmp = TempDirGuard::new("dedup_custom");
    let home_dir = tmp.0.join("home");
    let cfg_a = tmp.write_file("custom/a.yaml", "apiVersion: v1\n");
    let cfg_b = tmp.write_file("custom/b.yaml", "apiVersion: v1\n");
    let cfg_c = tmp.write_file("custom/c.yaml", "apiVersion: v1\n");
    let joined = std::env::join_paths([&cfg_a, &cfg_b]).expect("join kubeconfig paths");

    let custom_b = if cfg!(windows) {
        cfg_b.to_string_lossy().to_uppercase()
    } else {
        cfg_b.to_string_lossy().into_owned()
    };
    let custom_paths = vec![custom_b, cfg_c.to_string_lossy().into_owned()];

    let resolved = resolve_kubeconfig_paths_from_env(
        Some(joined.as_os_str()),
        Some(home_dir.as_os_str()),
        &custom_paths,
    );

    assert_eq!(
        resolved,
        vec![
            OrbitConfig::normalize_path(&cfg_a.to_string_lossy()),
            OrbitConfig::normalize_path(&cfg_b.to_string_lossy()),
            OrbitConfig::normalize_path(&cfg_c.to_string_lossy()),
        ]
    );
}

#[test]
fn test_get_user_profile_reads_process_kubeconfig_env() {
    let _lock = env_lock().lock().unwrap_or_else(|e| e.into_inner());
    let tmp = TempDirGuard::new("process_env");
    let cfg_a = tmp.write_file("a.yaml", "apiVersion: v1\n");
    let cfg_b = tmp.write_file("b.yaml", "apiVersion: v1\n");
    let joined = std::env::join_paths([&cfg_a, &cfg_b]).expect("join kubeconfig paths");
    let _env_guard = KubeconfigEnvGuard::set(&joined);

    let manager = KubeManager::new_empty(OrbitConfig::default());
    let profile = manager.get_user_profile();

    assert_eq!(
        profile.kubeconfig_paths,
        vec![
            OrbitConfig::normalize_path(&cfg_a.to_string_lossy()),
            OrbitConfig::normalize_path(&cfg_b.to_string_lossy()),
        ]
    );
}

fn single_ctx_yaml(name: &str, server: &str, token: &str) -> String {
    format!(
        r#"apiVersion: v1
kind: Config
clusters:
- name: {name}-cl
  cluster:
    server: {server}
users:
- name: {name}-usr
  user:
    token: {token}
contexts:
- name: {name}
  context:
    cluster: {name}-cl
    user: {name}-usr
"#
    )
}

fn multi_ctx_yaml(entries: &[(&str, &str, &str)]) -> String {
    let mut out = String::from("apiVersion: v1\nkind: Config\nclusters:\n");
    for (name, server, _) in entries {
        out.push_str(&format!(
            "- name: {name}-cl\n  cluster:\n    server: {server}\n"
        ));
    }
    out.push_str("users:\n");
    for (name, _, token) in entries {
        out.push_str(&format!("- name: {name}-usr\n  user:\n    token: {token}\n"));
    }
    out.push_str("contexts:\n");
    for (name, _, _) in entries {
        out.push_str(&format!(
            "- name: {name}\n  context:\n    cluster: {name}-cl\n    user: {name}-usr\n"
        ));
    }
    out
}

#[test]
fn test_reload_kubeconfigs_live_adds_and_removes_contexts_from_external_file() {
    let _lock = env_lock().lock().unwrap_or_else(|e| e.into_inner());
    let tmp = TempDirGuard::new("live_add_remove");
    let cfg_path = tmp.write_file(
        "config.yaml",
        &single_ctx_yaml("ctx-1", "https://127.0.0.1:6441", "tok-1"),
    );
    let _env_guard = KubeconfigEnvGuard::set(&cfg_path.as_os_str().to_os_string());

    let mut manager = KubeManager::new_empty(OrbitConfig::default());
    manager.reload_kubeconfigs();
    assert_eq!(manager.get_clusters().len(), 1);
    assert_eq!(manager.reload_kubeconfigs_live(), KubeconfigSyncOutcome::NoChange);

    std::fs::write(
        &cfg_path,
        multi_ctx_yaml(&[
            ("ctx-1", "https://127.0.0.1:6441", "tok-1"),
            ("ctx-2", "https://127.0.0.1:6442", "tok-2"),
        ]),
    )
    .expect("write updated kubeconfig with ctx-2");

    assert_eq!(
        manager.reload_kubeconfigs_live(),
        KubeconfigSyncOutcome::Updated {
            added_contexts: vec!["ctx-2".to_string()],
            removed_contexts: Vec::new(),
            active_change: ActiveContextSyncChange::None,
            pooled_changes: Vec::new(),
        }
    );
    assert_eq!(manager.get_clusters().len(), 2);

    std::fs::write(
        &cfg_path,
        single_ctx_yaml("ctx-2", "https://127.0.0.1:6442", "tok-2"),
    )
    .expect("write updated kubeconfig removing ctx-1");

    assert_eq!(
        manager.reload_kubeconfigs_live(),
        KubeconfigSyncOutcome::Updated {
            added_contexts: Vec::new(),
            removed_contexts: vec!["ctx-1".to_string()],
            active_change: ActiveContextSyncChange::None,
            pooled_changes: Vec::new(),
        }
    );
    assert_eq!(manager.get_clusters().len(), 1);
    assert_eq!(manager.get_clusters()[0].id, "ctx-2");
}

#[test]
fn test_reload_kubeconfigs_live_preserves_valid_clusters_on_transient_parse_error_and_empty_file() {
    let _lock = env_lock().lock().unwrap_or_else(|e| e.into_inner());
    let tmp = TempDirGuard::new("live_transient");
    let cfg_path = tmp.write_file(
        "config.yaml",
        &single_ctx_yaml("ctx-valid", "https://127.0.0.1:6443", "tok-1"),
    );
    let _env_guard = KubeconfigEnvGuard::set(&cfg_path.as_os_str().to_os_string());

    let mut manager = KubeManager::new_empty(OrbitConfig::default());
    manager.reload_kubeconfigs();
    assert_eq!(manager.get_clusters().len(), 1);

    std::fs::write(&cfg_path, "not: [valid: yaml").expect("write malformed yaml");
    assert!(matches!(
        manager.reload_kubeconfigs_live(),
        KubeconfigSyncOutcome::TransientError { .. }
    ));
    assert_eq!(manager.get_clusters().len(), 1);
    assert_eq!(manager.get_clusters()[0].id, "ctx-valid");

    std::fs::write(&cfg_path, "   \n\t").expect("write empty file");
    assert!(matches!(
        manager.reload_kubeconfigs_live(),
        KubeconfigSyncOutcome::TransientError { .. }
    ));
    assert_eq!(manager.get_clusters().len(), 1);
    assert_eq!(manager.get_clusters()[0].id, "ctx-valid");

    std::fs::write(
        &cfg_path,
        single_ctx_yaml("ctx-recovered", "https://127.0.0.1:6444", "tok-2"),
    )
    .expect("write recovered yaml");
    assert_eq!(
        manager.reload_kubeconfigs_live(),
        KubeconfigSyncOutcome::Updated {
            added_contexts: vec!["ctx-recovered".to_string()],
            removed_contexts: vec!["ctx-valid".to_string()],
            active_change: ActiveContextSyncChange::None,
            pooled_changes: Vec::new(),
        }
    );
    assert_eq!(manager.get_clusters()[0].id, "ctx-recovered");
}

#[test]
fn test_reload_kubeconfigs_live_never_overwrites_orbit_managed_pasted_import() {
    let _lock = env_lock().lock().unwrap_or_else(|e| e.into_inner());
    let tmp = TempDirGuard::new("live_managed_precedence");
    let config_dir = OrbitConfig::config_dir().expect("orbit config dir");
    let managed_path = config_dir
        .join("kubeconfigs")
        .join(format!("test_managed_live_{}.yaml", std::process::id()));
    if let Some(parent) = managed_path.parent() {
        std::fs::create_dir_all(parent).expect("create managed dir");
    }
    std::fs::write(
        &managed_path,
        single_ctx_yaml("pasted-ctx", "https://server-a.example.com", "tok-a"),
    )
    .expect("write managed kubeconfig");

    let ext_path = tmp.write_file(
        "external.yaml",
        &single_ctx_yaml("pasted-ctx", "https://server-b.example.com", "tok-b"),
    );
    let _env_guard = KubeconfigEnvGuard::set(&ext_path.as_os_str().to_os_string());

    let mut cfg = OrbitConfig::default();
    cfg.update_custom_kubeconfig_paths(vec![managed_path.to_string_lossy().into_owned()]);
    assert!(
        matches!(
            KubeManager::classify_kubeconfig_path(&managed_path.to_string_lossy()),
            ClusterConfigSource::OrbitManaged { .. }
        ),
        "managed_path={} config_dir={:?}",
        managed_path.display(),
        OrbitConfig::config_dir()
    );
    let mut manager = KubeManager::new_empty(cfg);
    manager.reload_kubeconfigs();

    // Update external file so reload_kubeconfigs_live commits an update.
    std::fs::write(
        &ext_path,
        multi_ctx_yaml(&[
            ("pasted-ctx", "https://server-b.example.com", "tok-b"),
            ("ext-only", "https://ext.example.com", "tok-ext"),
        ]),
    )
    .expect("write updated external kubeconfig");

    let outcome = manager.reload_kubeconfigs_live();
    let _ = std::fs::remove_file(&managed_path);

    assert_eq!(
        outcome,
        KubeconfigSyncOutcome::Updated {
            added_contexts: vec!["ext-only".to_string()],
            removed_contexts: Vec::new(),
            active_change: ActiveContextSyncChange::None,
            pooled_changes: Vec::new(),
        }
    );
    let pasted = manager
        .get_clusters()
        .into_iter()
        .find(|c| c.id == "pasted-ctx")
        .expect("pasted-ctx present");
    assert_eq!(
        pasted.server_url.as_deref(),
        Some("https://server-a.example.com")
    );
    assert!(matches!(
        manager.context_sources.get("pasted-ctx"),
        Some(ClusterConfigSource::OrbitManaged { .. })
    ));
}

#[test]
fn test_reload_kubeconfigs_live_detects_active_token_or_endpoint_change_and_removal() {
    let _lock = env_lock().lock().unwrap_or_else(|e| e.into_inner());
    let tmp = TempDirGuard::new("live_active_change");
    let cfg_path = tmp.write_file(
        "config.yaml",
        &multi_ctx_yaml(&[
            ("ctx-1", "https://127.0.0.1:6441", "tok-1"),
            ("ctx-2", "https://127.0.0.1:6442", "tok-2"),
        ]),
    );
    let _env_guard = KubeconfigEnvGuard::set(&cfg_path.as_os_str().to_os_string());

    let mut manager = KubeManager::new_empty(OrbitConfig::default());
    manager.reload_kubeconfigs();
    manager.active_context = Some("ctx-1".to_string());

    // Change unrelated ctx-2 token -> active_change is Unchanged
    std::fs::write(
        &cfg_path,
        multi_ctx_yaml(&[
            ("ctx-1", "https://127.0.0.1:6441", "tok-1"),
            ("ctx-2", "https://127.0.0.1:6442", "tok-2-new"),
        ]),
    )
    .expect("write ctx-2 token change");
    assert_eq!(
        manager.reload_kubeconfigs_live(),
        KubeconfigSyncOutcome::Updated {
            added_contexts: Vec::new(),
            removed_contexts: Vec::new(),
            active_change: ActiveContextSyncChange::Unchanged,
            pooled_changes: Vec::new(),
        }
    );

    // Change active ctx-1 token -> CredentialsOrEndpointChanged
    std::fs::write(
        &cfg_path,
        multi_ctx_yaml(&[
            ("ctx-1", "https://127.0.0.1:6441", "tok-1-rotated"),
            ("ctx-2", "https://127.0.0.1:6442", "tok-2-new"),
        ]),
    )
    .expect("write ctx-1 token change");
    assert_eq!(
        manager.reload_kubeconfigs_live(),
        KubeconfigSyncOutcome::Updated {
            added_contexts: Vec::new(),
            removed_contexts: Vec::new(),
            active_change: ActiveContextSyncChange::CredentialsOrEndpointChanged {
                context_name: "ctx-1".to_string(),
            },
            pooled_changes: Vec::new(),
        }
    );

    // Remove active ctx-1 -> Removed, while active_context remains set
    std::fs::write(
        &cfg_path,
        single_ctx_yaml("ctx-2", "https://127.0.0.1:6442", "tok-2-new"),
    )
    .expect("write ctx-1 removal");
    assert_eq!(
        manager.reload_kubeconfigs_live(),
        KubeconfigSyncOutcome::Updated {
            added_contexts: Vec::new(),
            removed_contexts: vec!["ctx-1".to_string()],
            active_change: ActiveContextSyncChange::Removed {
                context_name: "ctx-1".to_string(),
            },
            pooled_changes: Vec::new(),
        }
    );
    assert_eq!(manager.active_context.as_deref(), Some("ctx-1"));
}

#[tokio::test]
async fn test_refresh_active_client_from_kubeconfig_preserves_port_forward_and_log_cancels() {
    let kc = Kubeconfig::from_yaml(&single_ctx_yaml(
        "ctx-1",
        "https://127.0.0.1:1",
        "tok-refreshed",
    ))
    .expect("parse kubeconfig");

    let mut manager = KubeManager::new_from_kubeconfig(Some(kc), OrbitConfig::default());
    manager.active_context = Some("ctx-1".to_string());

    let (pf_tx, pf_rx) = tokio::sync::oneshot::channel::<()>();
    let pf_handle = tokio::spawn(async move {
        let _ = pf_rx.await;
    });
    manager
        .port_forward_cancel
        .entry("ctx-1".to_string())
        .or_default()
        .insert("pf-1".to_string(), (pf_tx, pf_handle));

    let outcome = manager
        .refresh_active_client_from_kubeconfig()
        .await
        .expect("refresh succeeds even when server unreachable");

    assert_eq!(outcome.context_name, "ctx-1");
    assert!(!outcome.healthy);
    assert!(manager.connections.contains_key("ctx-1"));
    assert!(manager.has_active_port_forwards("ctx-1"));

    // Clean up dummy port forward task.
    manager.cancel_active_tasks();
}

fn mock_client() -> Client {
    let uri: Uri = "http://127.0.0.1:1".parse().expect("valid uri");
    let cfg = Config::new(uri);
    Client::try_from(cfg).expect("build mock client")
}

fn healthy_outcome(context_name: &str, version: &str) -> ClusterSwitchOutcome {
    ClusterSwitchOutcome {
        context_name: context_name.to_string(),
        healthy: true,
        k8s_version: Some(version.to_string()),
        error_message: None,
    }
}

#[tokio::test]
async fn test_pool_keeps_multiple_connected_clients_and_reports_all_healthy() {
    let kc = Kubeconfig::from_yaml(&multi_ctx_yaml(&[
        ("ctx-a", "https://127.0.0.1:6441", "tok-a"),
        ("ctx-b", "https://127.0.0.1:6442", "tok-b"),
        ("ctx-c", "https://127.0.0.1:6443", "tok-c"),
    ]))
    .expect("parse kubeconfig");
    let mut manager = KubeManager::new_from_kubeconfig(Some(kc), OrbitConfig::default());

    manager.register_pooled_connection(
        "ctx-a".to_string(),
        mock_client(),
        &healthy_outcome("ctx-a", "v1.30.0"),
        true,
    );
    manager.register_pooled_connection(
        "ctx-b".to_string(),
        mock_client(),
        &healthy_outcome("ctx-b", "v1.31.0"),
        true,
    );

    assert!(manager.active_client_for_context("ctx-a").is_some());
    assert!(manager.active_client_for_context("ctx-b").is_some());
    assert!(manager.active_client_for_context("ctx-c").is_none());
    assert_eq!(manager.connected_cluster_ids(), vec!["ctx-b", "ctx-a"]);

    let clusters = manager.get_clusters();
    assert_eq!(
        clusters.iter().find(|c| c.id == "ctx-a").map(|c| c.status.as_str()),
        Some("healthy")
    );
    assert_eq!(
        clusters.iter().find(|c| c.id == "ctx-b").map(|c| c.status.as_str()),
        Some("healthy")
    );
    assert_eq!(
        clusters.iter().find(|c| c.id == "ctx-c").map(|c| c.status.as_str()),
        Some("offline")
    );

    let switched = manager
        .activate_pooled_context("ctx-a")
        .expect("ctx-a is pooled and healthy");
    assert_eq!(switched.context_name, "ctx-a");
    assert_eq!(switched.k8s_version.as_deref(), Some("v1.30.0"));
    assert_eq!(manager.active_context.as_deref(), Some("ctx-a"));
    assert_eq!(manager.connected_cluster_ids(), vec!["ctx-a", "ctx-b"]);
}

#[tokio::test]
async fn test_disconnect_cluster_removes_only_target_and_falls_back_to_mru() {
    let mut manager = KubeManager::new_empty(OrbitConfig::default());
    for name in ["ctx-a", "ctx-b", "ctx-c"] {
        manager.register_pooled_connection(
            name.to_string(),
            mock_client(),
            &healthy_outcome(name, "v1.31.0"),
            true,
        );
    }

    let out_c = manager.disconnect_cluster("ctx-c");
    assert_eq!(out_c.previous_context.as_deref(), Some("ctx-c"));
    assert_eq!(out_c.next_active_context.as_deref(), Some("ctx-b"));
    assert_eq!(manager.active_context.as_deref(), Some("ctx-b"));
    assert!(manager.is_cluster_connected("ctx-a"));
    assert!(manager.is_cluster_connected("ctx-b"));
    assert!(!manager.is_cluster_connected("ctx-c"));

    // Disconnect background ctx-a -> active ctx-b unchanged.
    let out_a = manager.disconnect_cluster("ctx-a");
    assert_eq!(out_a.previous_context.as_deref(), Some("ctx-a"));
    assert_eq!(out_a.next_active_context.as_deref(), Some("ctx-b"));
    assert_eq!(manager.active_context.as_deref(), Some("ctx-b"));

    // Disconnect last cluster ctx-b -> next_active_context is None.
    let out_b = manager.disconnect_cluster("ctx-b");
    assert_eq!(out_b.previous_context.as_deref(), Some("ctx-b"));
    assert_eq!(out_b.next_active_context, None);
    assert!(manager.active_context.is_none());
}

#[tokio::test]
async fn test_lru_eviction_respects_soft_cap_and_protects_active_port_forwards_and_terminals() {
    let mut manager = KubeManager::new_empty(OrbitConfig::default());
    for name in ["c1", "c2", "c3", "c4", "c5", "c6"] {
        manager.register_pooled_connection(
            name.to_string(),
            mock_client(),
            &healthy_outcome(name, "v1.31.0"),
            true,
        );
    }

    // Oldest idle non-active cluster is c1.
    assert_eq!(
        manager.select_lru_eviction_candidate(DEFAULT_MAX_CONCURRENT_CLUSTERS, |_| false),
        Some("c1".to_string())
    );

    // Protect c1 with an active port-forward -> selects c2.
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let handle = tokio::spawn(async move {
        let _ = rx.await;
    });
    manager
        .port_forward_cancel
        .entry("c1".to_string())
        .or_default()
        .insert("pf-1".to_string(), (tx, handle));
    assert_eq!(
        manager.select_lru_eviction_candidate(DEFAULT_MAX_CONCURRENT_CLUSTERS, |_| false),
        Some("c2".to_string())
    );

    // Protect c2 via callback (e.g., active pod terminal) -> selects c3.
    assert_eq!(
        manager.select_lru_eviction_candidate(DEFAULT_MAX_CONCURRENT_CLUSTERS, |id| id == "c2"),
        Some("c3".to_string())
    );

    // When all background clusters are protected, return None (soft cap).
    assert_eq!(
        manager.select_lru_eviction_candidate(DEFAULT_MAX_CONCURRENT_CLUSTERS, |_| true),
        None
    );

    manager.cancel_active_tasks();
}

#[tokio::test]
async fn test_reload_kubeconfigs_live_detects_background_pooled_credential_change_and_removal() {
    let _lock = env_lock().lock().unwrap_or_else(|e| e.into_inner());
    let tmp = TempDirGuard::new("live_pooled_change");
    let cfg_path = tmp.write_file(
        "config.yaml",
        &multi_ctx_yaml(&[
            ("ctx-a", "https://127.0.0.1:6441", "tok-a"),
            ("ctx-b", "https://127.0.0.1:6442", "tok-b"),
        ]),
    );
    let _env_guard = KubeconfigEnvGuard::set(&cfg_path.as_os_str().to_os_string());

    let mut manager = KubeManager::new_empty(OrbitConfig::default());
    manager.reload_kubeconfigs();
    manager.register_pooled_connection(
        "ctx-b".to_string(),
        mock_client(),
        &healthy_outcome("ctx-b", "v1.31.0"),
        true,
    );
    manager.register_pooled_connection(
        "ctx-a".to_string(),
        mock_client(),
        &healthy_outcome("ctx-a", "v1.31.0"),
        true,
    );

    // Rotate token for background pooled ctx-b only.
    std::fs::write(
        &cfg_path,
        multi_ctx_yaml(&[
            ("ctx-a", "https://127.0.0.1:6441", "tok-a"),
            ("ctx-b", "https://127.0.0.1:6442", "tok-b-rotated"),
        ]),
    )
    .expect("write ctx-b token change");

    assert_eq!(
        manager.reload_kubeconfigs_live(),
        KubeconfigSyncOutcome::Updated {
            added_contexts: Vec::new(),
            removed_contexts: Vec::new(),
            active_change: ActiveContextSyncChange::Unchanged,
            pooled_changes: vec![PooledContextSyncChange::CredentialsOrEndpointChanged {
                context_name: "ctx-b".to_string(),
            }],
        }
    );

    // Remove background pooled ctx-b.
    std::fs::write(
        &cfg_path,
        single_ctx_yaml("ctx-a", "https://127.0.0.1:6441", "tok-a"),
    )
    .expect("write ctx-b removal");

    assert_eq!(
        manager.reload_kubeconfigs_live(),
        KubeconfigSyncOutcome::Updated {
            added_contexts: Vec::new(),
            removed_contexts: vec!["ctx-b".to_string()],
            active_change: ActiveContextSyncChange::Unchanged,
            pooled_changes: vec![PooledContextSyncChange::Removed {
                context_name: "ctx-b".to_string(),
            }],
        }
    );
}

#[test]
fn test_normalize_unspecified_cluster_url_rewrites_ipv4_and_ipv6_bind_hosts() {
    let cases = [
        ("https://0.0.0.0:59189", "https://127.0.0.1:59189"),
        (
            "https://0.0.0.0:59189/k8s/clusters/local?timeout=5s",
            "https://127.0.0.1:59189/k8s/clusters/local?timeout=5s",
        ),
        ("https://0.0.0.0", "https://127.0.0.1"),
        ("http://0.0.0.0:8080", "http://127.0.0.1:8080"),
        ("https://[::]:6443", "https://[::1]:6443"),
        ("https://[::]", "https://[::1]"),
    ];

    for (input, expected) in cases {
        let uri: http::Uri = input.parse().expect("valid input uri");
        let expected_uri: http::Uri = expected.parse().expect("valid expected uri");
        assert_eq!(
            KubeManager::normalize_unspecified_cluster_url(&uri),
            expected_uri,
            "input: {input}"
        );
    }
}

#[test]
fn test_normalize_unspecified_cluster_url_leaves_routable_hosts_unchanged() {
    let unchanged = [
        "https://127.0.0.1:6443",
        "https://10.0.0.1:6443/api",
        "https://api.prod.example.com:6443/v1",
        "https://[::1]:6443",
        "https://[2001:db8::1]:6443",
    ];

    for input in unchanged {
        let uri: http::Uri = input.parse().expect("valid input uri");
        assert_eq!(
            KubeManager::normalize_unspecified_cluster_url(&uri),
            uri,
            "input should remain unchanged: {input}"
        );
    }
}

#[test]
fn test_normalized_unspecified_cluster_url_honors_loopback_no_proxy() {
    let proxy_cfg = serde_json::json!({
        "enabled": true,
        "host": "proxy.corp.internal",
        "port": 8080,
        "noProxy": "127.0.0.1,localhost,::1"
    });
    let k3d_uri: http::Uri = "https://0.0.0.0:59189".parse().expect("valid uri");
    let normalized = KubeManager::normalize_unspecified_cluster_url(&k3d_uri);
    assert_eq!(
        KubeManager::resolve_proxy_uri_for_cluster(&proxy_cfg, &normalized),
        None
    );
}
