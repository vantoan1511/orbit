use super::*;
use std::path::PathBuf;
use std::sync::Arc;
use uuid::Uuid;

struct EnvGuard {
    saved: Vec<(String, Option<std::ffi::OsString>)>,
}

impl EnvGuard {
    fn new(vars: &[(&str, Option<&str>)]) -> Self {
        let mut saved = Vec::with_capacity(vars.len());
        for (key, val) in vars {
            saved.push(((*key).to_string(), std::env::var_os(key)));
            // SAFETY: Caller holds AUTOSTART_TEST_LOCK serializing env mutations in tests.
            unsafe {
                match val {
                    Some(v) => std::env::set_var(key, v),
                    None => std::env::remove_var(key),
                }
            }
        }
        Self { saved }
    }
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        for (key, prev) in &self.saved {
            // SAFETY: Caller holds AUTOSTART_TEST_LOCK serializing env mutations in tests.
            unsafe {
                match prev {
                    Some(v) => std::env::set_var(key, v),
                    None => std::env::remove_var(key),
                }
            }
        }
    }
}

fn temp_test_dir(prefix: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("orbit-autostart-{prefix}-{}", Uuid::new_v4()));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

#[test]
fn test_json_sandbox_backend_register_list_unregister_roundtrip() {
    let dir = temp_test_dir("json-sandbox");
    let file_path = dir.join("autostart-dev.json");

    let backend = JsonSandboxBackend::new(file_path.clone());
    assert!(backend.list().unwrap().is_empty());

    let entry = AutostartEntry {
        name: "Orbit Dev".to_string(),
        executable: PathBuf::from(r"C:\dev\orbit.exe"),
        args: vec!["--hidden".to_string()],
    };
    backend.register(&entry).unwrap();

    // Verify persistence across fresh backend instances
    let reloaded = JsonSandboxBackend::new(file_path.clone());
    let listed = reloaded.list().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "Orbit Dev");
    assert!(listed[0].raw_value.contains("orbit.exe"));
    assert!(listed[0].raw_value.contains("--hidden"));

    reloaded.unregister("Orbit Dev").unwrap();
    assert!(reloaded.list().unwrap().is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_dev_mode_defaults_to_json_sandbox_and_applies_mutations() {
    let _lock = AUTOSTART_TEST_LOCK.lock().unwrap();
    let dir = temp_test_dir("dev-default-sandbox");
    let _env = EnvGuard::new(&[
        ("ORBIT_DEV", Some("1")),
        ("ORBIT_ALLOW_DEV_AUTOSTART", None),
        ("ORBIT_CONFIG_DIR", Some(dir.to_str().unwrap())),
    ]);

    let svc = AutostartService::from_environment().unwrap();
    let initial = svc.status_snapshot();
    assert_eq!(initial.backend_kind, AutostartBackendKind::DevSandboxFile);
    assert_eq!(initial.app_name, "Orbit Dev");
    assert!(!initial.registered);

    let outcome = svc.set_enabled(true).unwrap();
    assert_eq!(outcome, ApplyOutcome::Applied);
    assert!(svc.is_enabled().unwrap());

    let after_enable = svc.status_snapshot();
    assert!(after_enable.registered);
    assert!(after_enable.command.is_some());
    assert!(dir.join("autostart-dev.json").exists());

    let outcome = svc.set_enabled(false).unwrap();
    assert_eq!(outcome, ApplyOutcome::Applied);
    assert!(!svc.is_enabled().unwrap());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_dev_mode_opt_in_env_selects_real_backend_with_orbit_dev_name() {
    let _lock = AUTOSTART_TEST_LOCK.lock().unwrap();
    let dir = temp_test_dir("dev-opt-in");
    let _env = EnvGuard::new(&[
        ("ORBIT_DEV", Some("1")),
        ("ORBIT_ALLOW_DEV_AUTOSTART", Some("1")),
        ("ORBIT_CONFIG_DIR", Some(dir.to_str().unwrap())),
    ]);

    let svc = AutostartService::from_environment().unwrap();
    let snap = svc.status_snapshot();
    assert_ne!(snap.backend_kind, AutostartBackendKind::DevSandboxFile);
    assert_eq!(snap.app_name, "Orbit Dev");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_prod_mode_reconcile_and_stale_cleanup() {
    let backend = Arc::new(InMemoryBackend::new());
    // Seed a stale cargo deps entry and legacy dev entry
    backend
        .register(&AutostartEntry {
            name: "Orbit".to_string(),
            executable: PathBuf::from(r"D:\Projects\orbit\target\debug\deps\orbit-abc123.exe"),
            args: vec!["--hidden".to_string()],
        })
        .unwrap();
    backend
        .register(&AutostartEntry {
            name: LEGACY_DEV_ENTRY_NAME.to_string(),
            executable: PathBuf::from(r"D:\Projects\orbit\target\debug\orbit.exe"),
            args: vec!["--hidden".to_string()],
        })
        .unwrap();

    let svc = AutostartService::new(
        backend.clone(),
        RunMode::Production,
        "Orbit".to_string(),
        PathBuf::from(r"C:\Program Files\Orbit\orbit.exe"),
        vec!["--hidden".to_string()],
    );

    let removed = svc.cleanup_stale().unwrap();
    assert!(removed >= 2);
    assert!(backend.list().unwrap().is_empty());

    // Reconcile enabled -> registers canonical entry
    svc.reconcile(true).unwrap();
    assert!(svc.is_enabled().unwrap());

    // Reconcile disabled -> removes entry
    svc.reconcile(false).unwrap();
    assert!(!svc.is_enabled().unwrap());
}

#[test]
fn test_status_snapshot_reports_backend_and_command() {
    let backend = Arc::new(InMemoryBackend::new());
    let svc = AutostartService::new(
        backend,
        RunMode::Production,
        "Orbit".to_string(),
        PathBuf::from(r"C:\Program Files\Orbit\orbit.exe"),
        vec!["--hidden".to_string()],
    );

    let before = svc.status_snapshot();
    assert_eq!(before.backend_kind, AutostartBackendKind::InMemory);
    assert!(!before.registered);
    assert!(before.command.is_none());

    svc.set_enabled(true).unwrap();
    let after = svc.status_snapshot();
    assert!(after.registered);
    assert!(after.command.as_deref().unwrap_or("").contains("orbit.exe"));
}

#[cfg(windows)]
#[test]
fn test_windows_sandbox_run_key_roundtrip_and_isolation() {
    let subkey = format!(r"Software\OrbitTest\{}", Uuid::new_v4());
    struct CleanupGuard(String);
    impl Drop for CleanupGuard {
        fn drop(&mut self) {
            let _ = windows::delete_test_subkey(&self.0);
        }
    }
    let _guard = CleanupGuard(subkey.clone());

    let backend = WindowsRunKeyBackend::sandbox(subkey);
    assert!(backend.list().unwrap().is_empty());

    let entry = AutostartEntry {
        name: "OrbitTestEntry".to_string(),
        executable: PathBuf::from(r"C:\Program Files\Orbit\orbit.exe"),
        args: vec!["--hidden".to_string()],
    };
    backend.register(&entry).unwrap();

    let listed = backend.list().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "OrbitTestEntry");
    assert!(listed[0].raw_value.contains("orbit.exe"));

    backend.unregister("OrbitTestEntry").unwrap();
    assert!(backend.list().unwrap().is_empty());
}

#[test]
fn test_file_backend_linux_and_macos_roundtrip_matches_app_name() {
    let dir = std::env::temp_dir().join(format!("orbit-file-autostart-{}", Uuid::new_v4()));
    let cases = [
        (
            "Orbit Dev",
            dir.join("autostart").join("orbit-dev.desktop"),
            AutostartBackendKind::LinuxDesktopEntry,
            "Exec=",
        ),
        (
            "Orbit Dev",
            dir.join("LaunchAgents").join("com.orbit-dev.app.plist"),
            AutostartBackendKind::MacOsLaunchAgent,
            "<key>ProgramArguments</key>",
        ),
    ];

    for (app_name, path, kind, expected_marker) in cases {
        let backend = Arc::new(FileAutostartBackend::for_path(app_name, path.clone(), kind));
        let svc = AutostartService::new(
            backend.clone(),
            RunMode::DevReal,
            app_name.to_string(),
            PathBuf::from("/usr/local/bin/orbit"),
            vec!["--hidden".to_string()],
        );

        assert!(!svc.is_enabled().unwrap());
        svc.set_enabled(true).unwrap();

        let entries = backend.list().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, app_name);
        assert!(entries[0].raw_value.contains(expected_marker));
        assert!(svc.is_enabled().unwrap());
        assert!(svc.status_snapshot().registered);

        svc.set_enabled(false).unwrap();
        assert!(!path.exists());
        assert!(!svc.is_enabled().unwrap());
    }

    let _ = std::fs::remove_dir_all(&dir);
}
