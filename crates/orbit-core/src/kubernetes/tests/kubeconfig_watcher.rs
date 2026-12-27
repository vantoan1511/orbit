use super::*;
use std::ffi::OsString;
use std::time::{SystemTime, UNIX_EPOCH};

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "orbit_kc_watcher_test_{label}_{}_{nanos}",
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

fn sample_kubeconfig(token: &str, server: &str, ca_data: &str, extra_ctx_token: &str) -> Kubeconfig {
    let yaml = format!(
        r#"apiVersion: v1
kind: Config
clusters:
- name: cluster-a
  cluster:
    server: {server}
    certificate-authority-data: {ca_data}
- name: cluster-b
  cluster:
    server: https://b.example.com
users:
- name: user-a
  user:
    token: {token}
- name: user-b
  user:
    token: {extra_ctx_token}
contexts:
- name: ctx-a
  context:
    cluster: cluster-a
    user: user-a
- name: ctx-b
  context:
    cluster: cluster-b
    user: user-b
"#
    );
    Kubeconfig::from_yaml(&yaml).expect("parse sample kubeconfig")
}

#[test]
fn test_resolve_watched_kubeconfig_paths_prefers_kubeconfig_env_and_keeps_missing_entries() {
    let tmp = TempDirGuard::new("env_missing");
    let home_dir = tmp.0.join("home");
    let _default = tmp.write_file("home/.kube/config", "apiVersion: v1\n");
    let cfg_a = tmp.write_file("custom/a.yaml", "apiVersion: v1\n");
    let missing_b = tmp.0.join("custom/not-yet-created.yaml");
    let joined = std::env::join_paths([&cfg_a, &missing_b]).expect("join paths");

    let resolved = resolve_watched_kubeconfig_paths(
        Some(joined.as_os_str()),
        Some(home_dir.as_os_str()),
        &[],
        None,
    );

    assert_eq!(resolved, vec![cfg_a, missing_b]);

    let empty = OsString::from("");
    let fallback = resolve_watched_kubeconfig_paths(
        Some(&empty),
        Some(home_dir.as_os_str()),
        &[],
        None,
    );
    assert_eq!(fallback, vec![home_dir.join(".kube").join("config")]);

    let sep_only = OsString::from(if cfg!(windows) { ";;" } else { "::" });
    let fallback_sep = resolve_watched_kubeconfig_paths(
        Some(&sep_only),
        Some(home_dir.as_os_str()),
        &[],
        None,
    );
    assert_eq!(fallback_sep, vec![home_dir.join(".kube").join("config")]);
}

#[test]
fn test_resolve_watched_kubeconfig_paths_excludes_orbit_managed_dir() {
    let tmp = TempDirGuard::new("managed_excl");
    let managed_dir = tmp.0.join("orbit/kubeconfigs");
    let managed_file = tmp.write_file("orbit/kubeconfigs/pasted.yaml", "apiVersion: v1\n");
    let external_file = tmp.write_file("external/prod.yaml", "apiVersion: v1\n");

    let managed_variant = if cfg!(windows) {
        managed_file.to_string_lossy().to_uppercase().replace('\\', "/")
    } else {
        managed_file.to_string_lossy().into_owned()
    };
    let external_dup = if cfg!(windows) {
        external_file.to_string_lossy().to_uppercase()
    } else {
        external_file.to_string_lossy().into_owned()
    };

    let resolved = resolve_watched_kubeconfig_paths(
        Some(external_file.as_os_str()),
        None,
        &[managed_variant, external_dup],
        Some(&managed_dir),
    );

    assert_eq!(resolved, vec![external_file]);
}

#[test]
fn test_context_connection_fingerprint_detects_token_endpoint_and_tls_changes() {
    let base = sample_kubeconfig("tok-1", "https://a.example.com", "Q0E=", "other-1");
    let same = sample_kubeconfig("tok-1", "https://a.example.com", "Q0E=", "other-1");
    let other_ctx_changed = sample_kubeconfig("tok-1", "https://a.example.com", "Q0E=", "other-2");
    let token_changed = sample_kubeconfig("tok-2", "https://a.example.com", "Q0E=", "other-1");
    let server_changed = sample_kubeconfig("tok-1", "https://a2.example.com", "Q0E=", "other-1");
    let ca_changed = sample_kubeconfig("tok-1", "https://a.example.com", "Q0Iy", "other-1");

    let base_fp = context_connection_fingerprint(&base, "ctx-a").expect("ctx-a fingerprint");
    assert_eq!(Some(base_fp.clone()), context_connection_fingerprint(&same, "ctx-a"));
    assert_eq!(
        Some(base_fp.clone()),
        context_connection_fingerprint(&other_ctx_changed, "ctx-a")
    );
    assert_ne!(Some(base_fp.clone()), context_connection_fingerprint(&token_changed, "ctx-a"));
    assert_ne!(Some(base_fp.clone()), context_connection_fingerprint(&server_changed, "ctx-a"));
    assert_ne!(Some(base_fp.clone()), context_connection_fingerprint(&ca_changed, "ctx-a"));

    let mut tls_skip_changed = base.clone();
    tls_skip_changed.clusters[0]
        .cluster
        .as_mut()
        .expect("cluster-a config")
        .insecure_skip_tls_verify = Some(true);
    assert_ne!(Some(base_fp), context_connection_fingerprint(&tls_skip_changed, "ctx-a"));

    assert!(context_connection_fingerprint(&base, "nonexistent").is_none());
}

#[test]
fn test_event_matches_watched_paths_ignores_access_and_matches_target_file() {
    let tmp = TempDirGuard::new("event_filter");
    let target = tmp.write_file("config", "apiVersion: v1\n");
    let sibling = tmp.write_file("other.yaml", "apiVersion: v1\n");
    let watched = vec![target.clone()];

    let access_event = Event {
        kind: EventKind::Access(notify::event::AccessKind::Read),
        paths: vec![target.clone()],
        attrs: Default::default(),
    };
    assert!(!event_matches_watched_paths(&access_event, &watched));

    let modify_sibling = Event {
        kind: EventKind::Modify(notify::event::ModifyKind::Data(
            notify::event::DataChange::Content,
        )),
        paths: vec![sibling],
        attrs: Default::default(),
    };
    assert!(!event_matches_watched_paths(&modify_sibling, &watched));

    let modify_target_path = if cfg!(windows) {
        PathBuf::from(target.to_string_lossy().to_uppercase())
    } else {
        target.clone()
    };
    let modify_target = Event {
        kind: EventKind::Modify(notify::event::ModifyKind::Data(
            notify::event::DataChange::Content,
        )),
        paths: vec![modify_target_path],
        attrs: Default::default(),
    };
    assert!(event_matches_watched_paths(&modify_target, &watched));

    let create_target = Event {
        kind: EventKind::Create(notify::event::CreateKind::File),
        paths: vec![target.clone()],
        attrs: Default::default(),
    };
    assert!(event_matches_watched_paths(&create_target, &watched));

    let remove_target = Event {
        kind: EventKind::Remove(notify::event::RemoveKind::File),
        paths: vec![target],
        attrs: Default::default(),
    };
    assert!(event_matches_watched_paths(&remove_target, &watched));
}

#[tokio::test]
async fn test_kubeconfig_watcher_debounces_burst_writes_and_handles_atomic_rename() {
    let tmp = TempDirGuard::new("debounce_rename");
    let cfg = tmp.write_file("dir1/config", "apiVersion: v1\n");
    let cfg_dir2 = tmp.write_file("dir2/extra.yaml", "apiVersion: v1\n");
    let tmp_staging = tmp.0.join("dir1/config.tmp");

    // Pre-create staging file before starting the burst so the timed window only measures
    // watched-file mutations and the atomic rename (Windows CI I/O can stall under load).
    std::fs::write(&tmp_staging, "apiVersion: v1\n# renamed\n").expect("write staging");

    let debounce = Duration::from_millis(400);
    let (handle, mut change_rx) =
        KubeconfigWatcherHandle::start(vec![cfg.clone()], debounce)
            .expect("start watcher");

    // Rapid burst of writes followed by atomic rename.
    for i in 0..5 {
        std::fs::write(&cfg, format!("apiVersion: v1\n# write {i}\n")).expect("burst write");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    std::fs::rename(&tmp_staging, &cfg).expect("atomic rename");

    let first = tokio::time::timeout(Duration::from_secs(5), change_rx.recv())
        .await
        .expect("timed out waiting for debounced event");
    assert_eq!(first, Some(()));

    // Confirm burst coalesced with no immediate trailing duplicate.
    // Wait longer than `debounce` so a late uncoalesced event would be caught.
    let extra = tokio::time::timeout(Duration::from_millis(600), change_rx.recv()).await;
    assert!(extra.is_err(), "expected burst to coalesce into a single debounced notification");

    // Update watched paths to a second directory and verify events there are delivered.
    handle.update_paths(vec![cfg_dir2.clone()]);
    std::fs::write(&cfg_dir2, "apiVersion: v1\n# updated dir2\n").expect("write dir2");

    let second = tokio::time::timeout(Duration::from_secs(5), change_rx.recv())
        .await
        .expect("timed out waiting for dir2 event");
    assert_eq!(second, Some(()));
}
