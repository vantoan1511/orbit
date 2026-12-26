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
