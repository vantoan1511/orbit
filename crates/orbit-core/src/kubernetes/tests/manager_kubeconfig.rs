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

    let (log_tx, mut log_rx) = tokio::sync::oneshot::channel::<()>();
    manager.log_cancel.push(log_tx);

    let (pf_tx, pf_rx) = tokio::sync::oneshot::channel::<()>();
    let pf_handle = tokio::spawn(async move {
        let _ = pf_rx.await;
    });
    manager
        .port_forward_cancel
        .insert("pf-1".to_string(), (pf_tx, pf_handle));

    let outcome = manager
        .refresh_active_client_from_kubeconfig()
        .await
        .expect("refresh succeeds even when server unreachable");

    assert_eq!(outcome.context_name, "ctx-1");
    assert!(!outcome.healthy);
    assert!(manager.active_client.is_some());
    assert_eq!(manager.log_cancel.len(), 1);
    assert!(manager.port_forward_cancel.contains_key("pf-1"));
    assert!(log_rx.try_recv().is_err(), "log cancel must not have fired");

    // Clean up dummy port forward task.
    if let Some((tx, handle)) = manager.port_forward_cancel.remove("pf-1") {
        let _ = tx.send(());
        let _ = handle.await;
    }
}
