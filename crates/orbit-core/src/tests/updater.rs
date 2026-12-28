use super::*;

#[test]
fn trusted_update_url_accepts_official_release_download() {
    assert!(is_trusted_update_url(
        "https://github.com/vantoan1511/orbit/releases/download/v1.0.0/orbit-1.0.0-windows-x64.exe"
    ));
    assert!(!is_trusted_update_url(
        "https://evil.example.com/vantoan1511/orbit/releases/download/v1.0.0/orbit.exe"
    ));
    assert!(!is_trusted_update_url(
        "http://github.com/vantoan1511/orbit/releases/download/v1.0.0/orbit.exe"
    ));
}

#[test]
fn extract_release_tag_parses_trusted_urls() {
    assert_eq!(
        extract_release_tag_from_url(
            "https://github.com/vantoan1511/orbit/releases/download/v0.20.9/Orbit_0.20.9_setup.exe"
        ),
        Some("v0.20.9")
    );
    assert_eq!(
        extract_release_tag_from_url(
            "https://github.com/vantoan1511/orbit/releases/download//Orbit.exe"
        ),
        None
    );
    assert_eq!(
        extract_release_tag_from_url("https://example.com/releases/download/v1.0.0/orbit.exe"),
        None
    );
}

#[test]
fn validate_update_target_enforces_bridge_policy() {
    let blocked = validate_update_target("0.20.3", "1.0.0");
    assert!(matches!(
        blocked,
        Err(UpdaterError::BridgeRequired {
            bridge_tag: "v0.20.9",
            ..
        })
    ));

    assert!(validate_update_target("0.20.3", "0.20.9").is_ok());
    assert!(validate_update_target("0.20.9", "1.0.0").is_ok());
    assert!(validate_update_target("1.0.0", "1.1.0").is_ok());
}

#[test]
fn validate_update_request_rejects_untrusted_and_bridge_bypass() {
    assert!(matches!(
        validate_update_request(
            "0.20.9",
            "1.0.0",
            "https://example.com/v1.0.0/orbit.exe"
        ),
        Err(UpdaterError::UntrustedUrl(_))
    ));

    assert!(matches!(
        validate_update_request(
            "0.20.3",
            "0.20.9",
            "https://github.com/vantoan1511/orbit/releases/download/v1.0.0/orbit-native-1.0.0-windows-x64.exe"
        ),
        Err(UpdaterError::BridgeRequired { .. })
    ));

    assert!(
        validate_update_request(
            "0.20.9",
            "1.0.0",
            "https://github.com/vantoan1511/orbit/releases/download/v1.0.0/orbit-native-1.0.0-windows-x64.exe"
        )
        .is_ok()
    );
}

fn asset(name: &str, url: &str) -> GithubReleaseAsset {
    GithubReleaseAsset {
        name: name.to_string(),
        browser_download_url: url.to_string(),
        size: Some(1024),
    }
}

#[test]
fn select_platform_asset_windows_prefers_native_for_v1_and_legacy_for_v0() {
    let assets = vec![
        asset("Orbit_1.0.0_x64.msi", "https://example.com/msi"),
        asset("Orbit_1.0.0_x64.zip", "https://example.com/zip"),
        asset("Orbit_1.0.0_x64_setup.exe", "https://example.com/legacy"),
        asset(
            "orbit-native-1.0.0-windows-x64-setup.exe",
            "https://example.com/native",
        ),
    ];

    let v1 = semver::Version::new(1, 0, 0);
    let (selected, kind) =
        select_platform_asset(&assets, Platform::WindowsX64, &v1).expect("v1 asset");
    assert_eq!(selected.name, "orbit-native-1.0.0-windows-x64-setup.exe");
    assert_eq!(kind, UpdateArtifactKind::Installer);

    let v0 = semver::Version::new(0, 20, 9);
    let (selected_v0, kind_v0) =
        select_platform_asset(&assets, Platform::WindowsX64, &v0).expect("v0 asset");
    assert_eq!(selected_v0.name, "Orbit_1.0.0_x64_setup.exe");
    assert_eq!(kind_v0, UpdateArtifactKind::Installer);
}

#[test]
fn select_platform_asset_matches_standalone_binaries() {
    let assets = vec![
        asset(
            "orbit-1.1.0-windows-x64-portable.exe.sha256",
            "https://example.com/win.sha256",
        ),
        asset(
            "orbit-1.1.0-windows-x64-portable.exe",
            "https://example.com/win",
        ),
        asset("orbit-1.1.0-macos-arm64", "https://example.com/mac-arm64"),
        asset("orbit-1.1.0-linux-x64", "https://example.com/linux"),
    ];
    let v1 = semver::Version::new(1, 1, 0);

    let (win, win_kind) =
        select_platform_asset(&assets, Platform::WindowsX64, &v1).expect("win bin");
    assert_eq!(win.name, "orbit-1.1.0-windows-x64-portable.exe");
    assert_eq!(win_kind, UpdateArtifactKind::Binary);

    let (mac, mac_kind) =
        select_platform_asset(&assets, Platform::MacosArm64, &v1).expect("mac bin");
    assert_eq!(mac.name, "orbit-1.1.0-macos-arm64");
    assert_eq!(mac_kind, UpdateArtifactKind::Binary);

    let (linux, linux_kind) =
        select_platform_asset(&assets, Platform::LinuxX64, &v1).expect("linux bin");
    assert_eq!(linux.name, "orbit-1.1.0-linux-x64");
    assert_eq!(linux_kind, UpdateArtifactKind::Binary);
}

#[test]
fn find_checksum_asset_prefers_per_asset_over_sha256sums() {
    let assets = vec![
        asset("SHA256SUMS.txt", "https://example.com/SHA256SUMS.txt"),
        asset(
            "orbit-1.0.0-windows-x64.exe.sha256",
            "https://example.com/per-asset.sha256",
        ),
    ];

    let exact = find_checksum_asset(&assets, "orbit-1.0.0-windows-x64.exe").expect("exact");
    assert_eq!(exact.name, "orbit-1.0.0-windows-x64.exe.sha256");

    let fallback = find_checksum_asset(&assets, "orbit-1.0.0-linux-x64").expect("fallback");
    assert_eq!(fallback.name, "SHA256SUMS.txt");
}

#[test]
fn evaluate_github_release_blocks_pre_bridge_clients_from_v1() {
    let release = GithubReleaseItem {
        tag_name: Some("v1.0.0".to_string()),
        body: Some("Native release".to_string()),
        assets: vec![asset(
            "orbit-native-1.0.0-windows-x64.exe",
            "https://github.com/vantoan1511/orbit/releases/download/v1.0.0/orbit-native-1.0.0-windows-x64.exe",
        )],
        ..Default::default()
    };

    assert!(evaluate_github_release(&release, "0.20.3", Platform::WindowsX64).is_none());

    let (candidate, has_update) =
        evaluate_github_release(&release, "0.20.9", Platform::WindowsX64).expect("allowed");
    assert!(has_update);
    assert_eq!(candidate.version, "1.0.0");
    assert_eq!(candidate.artifact_kind, UpdateArtifactKind::Installer);
}

#[test]
fn aggregate_release_notes_sorts_descending_and_handles_empty_body() {
    let releases = vec![
        GithubReleaseItem {
            tag_name: Some("v0.7.0".to_string()),
            body: Some("Feature B".to_string()),
            ..Default::default()
        },
        GithubReleaseItem {
            tag_name: Some("v0.7.1".to_string()),
            body: Some("   ".to_string()),
            ..Default::default()
        },
        GithubReleaseItem {
            tag_name: Some("v0.6.0".to_string()),
            body: Some("Old".to_string()),
            ..Default::default()
        },
    ];

    let notes = aggregate_release_notes(&releases, "0.7.1", "0.6.0").expect("notes");
    assert_eq!(
        notes,
        "## Release v0.7.1\n\n_No release notes provided._\n\n## Release v0.7.0\n\nFeature B"
    );
}

#[test]
fn aggregate_release_notes_excludes_drafts_prerelease_flags_and_semver_prerelease_tags() {
    let releases = vec![
        GithubReleaseItem {
            tag_name: Some("v0.7.1".to_string()),
            body: Some("Draft".to_string()),
            draft: true,
            prerelease: false,
            ..Default::default()
        },
        GithubReleaseItem {
            tag_name: Some("v0.7.0".to_string()),
            body: Some("Flagged prerelease".to_string()),
            draft: false,
            prerelease: true,
            ..Default::default()
        },
        GithubReleaseItem {
            tag_name: Some("v0.7.0-rc.1".to_string()),
            body: Some("Unflagged semver prerelease".to_string()),
            draft: false,
            prerelease: false,
            ..Default::default()
        },
        GithubReleaseItem {
            tag_name: Some("v0.6.5".to_string()),
            body: Some("Stable 0.6.5".to_string()),
            ..Default::default()
        },
        GithubReleaseItem {
            tag_name: Some("v0.7.2".to_string()),
            body: Some("Stable 0.7.2".to_string()),
            ..Default::default()
        },
    ];

    let notes = aggregate_release_notes(&releases, "0.7.2", "0.6.0").expect("notes");
    assert_eq!(
        notes,
        "## Release v0.7.2\n\nStable 0.7.2\n\n## Release v0.6.5\n\nStable 0.6.5"
    );

    let only_non_stable = vec![releases[0].clone(), releases[1].clone(), releases[2].clone()];
    assert_eq!(
        aggregate_release_notes(&only_non_stable, "0.7.2", "0.6.0"),
        None
    );
}

#[test]
fn aggregate_release_notes_includes_stable_release_when_upgrading_from_prerelease() {
    let releases = vec![
        GithubReleaseItem {
            tag_name: Some("v1.0.0-rc.2".to_string()),
            body: Some("RC 2".to_string()),
            draft: false,
            prerelease: false,
            ..Default::default()
        },
        GithubReleaseItem {
            tag_name: Some("v1.0.0".to_string()),
            body: Some("GA release".to_string()),
            draft: false,
            prerelease: false,
            ..Default::default()
        },
    ];

    let notes = aggregate_release_notes(&releases, "1.0.0", "1.0.0-rc.1").expect("notes");
    assert_eq!(notes, "## Release v1.0.0\n\nGA release");
}

#[test]
fn evaluate_github_release_handles_prerelease_upgrade_and_rejects_prerelease_tag() {
    let stable = GithubReleaseItem {
        tag_name: Some("v1.0.0".to_string()),
        body: Some("GA release".to_string()),
        assets: vec![asset(
            "orbit-native-1.0.0-windows-x64.exe",
            "https://github.com/vantoan1511/orbit/releases/download/v1.0.0/orbit-native-1.0.0-windows-x64.exe",
        )],
        ..Default::default()
    };
    let (candidate, has_update) =
        evaluate_github_release(&stable, "1.0.0-rc.1", Platform::WindowsX64)
            .expect("stable upgrade from prerelease should be accepted");
    assert!(has_update);
    assert_eq!(candidate.version, "1.0.0");

    let unflagged_prerelease = GithubReleaseItem {
        tag_name: Some("v1.0.0-rc.1".to_string()),
        assets: stable.assets.clone(),
        ..Default::default()
    };
    assert!(
        evaluate_github_release(&unflagged_prerelease, "0.20.9", Platform::WindowsX64).is_none()
    );

    let build_meta = GithubReleaseItem {
        tag_name: Some("v1.0.0+build.1".to_string()),
        assets: stable.assets,
        ..Default::default()
    };
    let (_, build_has_update) =
        evaluate_github_release(&build_meta, "1.0.0", Platform::WindowsX64)
            .expect("build metadata release should still evaluate");
    assert!(!build_has_update);
}

#[test]
fn parse_sha256_for_asset_supports_sums_and_bare_files() {
    let hash = "a".repeat(64);
    let upper_hash = "A".repeat(64);

    let sums = format!(
        "{upper_hash}  orbit-1.0.0-windows-x64.exe\n{hash} *orbit-1.0.0-linux-x64\n"
    );
    assert_eq!(
        parse_sha256_for_asset(&sums, "orbit-1.0.0-windows-x64.exe").expect("win hash"),
        hash
    );
    assert_eq!(
        parse_sha256_for_asset(&sums, "orbit-1.0.0-linux-x64").expect("linux hash"),
        hash
    );
    assert_eq!(
        parse_sha256_for_asset(&upper_hash, "any.bin").expect("bare hash"),
        hash
    );
    assert!(matches!(
        parse_sha256_for_asset(&sums, "missing.exe"),
        Err(UpdaterError::InvalidChecksum(_))
    ));
    assert!(matches!(
        parse_sha256_for_asset("not-a-valid-hash", "any.bin"),
        Err(UpdaterError::InvalidChecksum(_))
    ));
}

#[test]
fn parse_sha256_manifest_entries_extracts_valid_pairs_and_skips_comments() {
    let hash_a = "A".repeat(64);
    let hash_b = "b".repeat(64);
    let manifest = format!(
        "# Orbit release checksums\n\n\
         {hash_a}  dist/orbit-native-1.2.0-windows-x64-setup.exe\n\
         not-a-hash  broken.exe\n\
         {hash_b} *orbit-1.2.0-linux-x64\n\
         only-one-token\n"
    );

    let entries = parse_sha256_manifest_entries(&manifest);
    assert_eq!(
        entries,
        vec![
            (
                "orbit-native-1.2.0-windows-x64-setup.exe".to_string(),
                "a".repeat(64)
            ),
            ("orbit-1.2.0-linux-x64".to_string(), hash_b),
        ]
    );
}

#[test]
fn compute_file_sha256_matches_known_vector() {
    let dir = std::env::temp_dir().join(format!("orbit_sha_test_{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).expect("create dir");
    let path = dir.join("hello.txt");
    std::fs::write(&path, b"abc").expect("write");

    let digest = compute_file_sha256(&path).expect("digest");
    assert_eq!(
        digest,
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

async fn spawn_mock_http_server(routes: Vec<(String, Vec<u8>, Option<usize>)>) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    let routes = std::sync::Arc::new(routes);

    tokio::spawn(async move {
        for _ in 0..4 {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let routes = routes.clone();
            tokio::spawn(async move {
                let mut buf = [0u8; 1024];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or("/");

                if let Some((_, body, advertised_len)) = routes.iter().find(|(p, _, _)| p == path) {
                    let len = advertised_len.unwrap_or(body.len());
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n"
                    );
                    let _ = socket.write_all(header.as_bytes()).await;
                    let _ = socket.write_all(body).await;
                } else {
                    let _ = socket
                        .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")
                        .await;
                }
            });
        }
    });

    format!("http://{addr}")
}

#[tokio::test]
async fn download_and_verify_rejects_untrusted_url_before_network() {
    let dir = std::env::temp_dir().join(format!("orbit_dl_untrusted_{}", uuid::Uuid::new_v4()));
    let candidate = UpdateCandidate {
        version: "1.0.0".to_string(),
        tag_name: "v1.0.0".to_string(),
        asset_name: "orbit-1.0.0-windows-x64.exe".to_string(),
        download_url: "https://evil.example.com/orbit.exe".to_string(),
        checksum_url: None,
        expected_size: None,
        artifact_kind: UpdateArtifactKind::Binary,
        release_notes: None,
    };

    let err = download_and_verify(&candidate, &dir, None)
        .await
        .expect_err("must reject untrusted");
    assert!(matches!(err, UpdaterError::UntrustedUrl(_)));
}

#[tokio::test]
async fn download_and_verify_sha256_happy_path_and_mismatch_cleanup() {
    let payload = b"orbit-native-binary-payload".to_vec();
    let expected_sha = {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        h.update(&payload);
        format!("{:x}", h.finalize())
    };
    let bad_sha = "0".repeat(64);

    let base = spawn_mock_http_server(vec![
        ("/orbit.exe".to_string(), payload.clone(), None),
        (
            "/good.sha256".to_string(),
            format!("{expected_sha}  orbit.exe\n").into_bytes(),
            None,
        ),
        (
            "/bad.sha256".to_string(),
            format!("{bad_sha}  orbit.exe\n").into_bytes(),
            None,
        ),
    ])
    .await;

    let dir = std::env::temp_dir().join(format!("orbit_dl_sha_{}", uuid::Uuid::new_v4()));
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);

    let good_candidate = UpdateCandidate {
        version: "1.0.0".to_string(),
        tag_name: "v1.0.0".to_string(),
        asset_name: "orbit.exe".to_string(),
        download_url: format!("{base}/orbit.exe"),
        checksum_url: Some(format!("{base}/good.sha256")),
        expected_size: Some(payload.len() as u64),
        artifact_kind: UpdateArtifactKind::Binary,
        release_notes: None,
    };

    let staged = download::download_and_verify_unchecked_origin(&good_candidate, &dir, Some(tx))
        .await
        .expect("good download");
    assert_eq!(staged.verification_mode, VerificationMode::Sha256);
    assert_eq!(staged.sha256, expected_sha);
    assert!(staged.staged_path.exists());
    assert!(!dir.join("orbit.exe.part").exists());
    assert!(rx.try_recv().is_ok());

    let bad_dir = std::env::temp_dir().join(format!("orbit_dl_bad_{}", uuid::Uuid::new_v4()));
    let bad_candidate = UpdateCandidate {
        checksum_url: Some(format!("{base}/bad.sha256")),
        ..good_candidate
    };
    let err = download::download_and_verify_unchecked_origin(&bad_candidate, &bad_dir, None)
        .await
        .expect_err("must fail checksum");
    assert!(matches!(err, UpdaterError::ChecksumMismatch { .. }));
    assert!(!bad_dir.join("orbit.exe.part").exists());
    assert!(!bad_dir.join("orbit.exe").exists());

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&bad_dir);
}

#[tokio::test]
async fn download_and_verify_handles_truncated_and_no_checksum_fallback() {
    let payload = b"short-body".to_vec();
    let base = spawn_mock_http_server(vec![
        ("/truncated.exe".to_string(), payload.clone(), Some(999)),
        ("/ok.exe".to_string(), payload.clone(), None),
    ])
    .await;

    let dir = std::env::temp_dir().join(format!("orbit_dl_trunc_{}", uuid::Uuid::new_v4()));
    let truncated = UpdateCandidate {
        version: "1.0.0".to_string(),
        tag_name: "v1.0.0".to_string(),
        asset_name: "truncated.exe".to_string(),
        download_url: format!("{base}/truncated.exe"),
        checksum_url: None,
        expected_size: Some(999),
        artifact_kind: UpdateArtifactKind::Binary,
        release_notes: None,
    };
    let err = download::download_and_verify_unchecked_origin(&truncated, &dir, None)
        .await
        .expect_err("truncated must fail");
    assert!(matches!(
        err,
        UpdaterError::Http(_) | UpdaterError::SizeMismatch { .. }
    ));
    assert!(!dir.join("truncated.exe.part").exists());

    let no_checksum = UpdateCandidate {
        asset_name: "ok.exe".to_string(),
        download_url: format!("{base}/ok.exe"),
        expected_size: Some(payload.len() as u64),
        ..truncated
    };
    let staged = download::download_and_verify_unchecked_origin(&no_checksum, &dir, None)
        .await
        .expect("fallback download");
    assert_eq!(
        staged.verification_mode,
        VerificationMode::TrustedHttpsContentLength
    );
    assert!(staged.staged_path.exists());

    let _ = std::fs::remove_dir_all(&dir);
}

struct FakeLauncher {
    result: Result<(), InstallerLaunchError>,
}

impl InstallerLauncher for FakeLauncher {
    fn launch(&self, _installer: &std::path::Path) -> Result<(), InstallerLaunchError> {
        self.result.clone()
    }
}

#[test]
fn apply_binary_update_replaces_target_and_creates_backup() {
    let dir = std::env::temp_dir().join(format!("orbit_apply_ok_{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).expect("dir");
    let target = dir.join("orbit.exe");
    let staged = dir.join("orbit-new.exe");
    std::fs::write(&target, b"old-binary").expect("write old");
    std::fs::write(&staged, b"new-binary-v2").expect("write new");

    let outcome = apply_binary_update(&staged, &target).expect("apply ok");
    match outcome {
        ApplyOutcome::BinaryReplaced {
            target_exe,
            backup_path,
        } => {
            assert_eq!(target_exe, target);
            assert!(backup_path.exists());
            assert_eq!(std::fs::read(&target).expect("read new"), b"new-binary-v2");
            assert_eq!(
                std::fs::read(&backup_path).expect("read bak"),
                b"old-binary"
            );
            assert!(!staged.exists());
        }
        other => panic!("expected BinaryReplaced, got {other:?}"),
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn apply_binary_update_rejects_missing_or_empty_staged_without_touching_target() {
    let dir = std::env::temp_dir().join(format!("orbit_apply_empty_{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).expect("dir");
    let target = dir.join("orbit.exe");
    let empty_staged = dir.join("empty.exe");
    std::fs::write(&target, b"original-bytes").expect("write old");
    std::fs::write(&empty_staged, b"").expect("write empty");

    assert!(matches!(
        apply_binary_update(&dir.join("missing.exe"), &target),
        Err(UpdaterError::InvalidStagedArtifact(_))
    ));
    assert!(matches!(
        apply_binary_update(&empty_staged, &target),
        Err(UpdaterError::InvalidStagedArtifact(_))
    ));
    assert_eq!(
        std::fs::read(&target).expect("read original"),
        b"original-bytes"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn apply_update_dispatches_installer_to_launcher() {
    let staged = StagedUpdate {
        version: "1.0.0".to_string(),
        asset_name: "orbit-native-1.0.0-windows-x64.exe".to_string(),
        artifact_kind: UpdateArtifactKind::Installer,
        staged_path: std::path::PathBuf::from("C:/tmp/orbit-native-1.0.0-windows-x64.exe"),
        sha256: "a".repeat(64),
        verification_mode: VerificationMode::Sha256,
    };

    let ok_launcher = FakeLauncher { result: Ok(()) };
    let res = apply_update(&staged, std::path::Path::new("C:/app/orbit.exe"), &ok_launcher)
        .expect("installer launch ok");
    assert!(matches!(res, ApplyOutcome::InstallerLaunched { .. }));

    let denied_launcher = FakeLauncher {
        result: Err(InstallerLaunchError::ElevationDenied),
    };
    let err = apply_update(
        &staged,
        std::path::Path::new("C:/app/orbit.exe"),
        &denied_launcher,
    )
    .expect_err("elevation denied");
    assert_eq!(
        err,
        UpdaterError::Launcher(InstallerLaunchError::ElevationDenied)
    );
}

#[test]
fn cleanup_stale_update_artifacts_removes_old_and_bak_only() {
    let dir = std::env::temp_dir().join(format!("orbit_cleanup_{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).expect("dir");
    let target = dir.join("orbit.exe");
    let old = dir.join("orbit.exe.old");
    let bak = dir.join("orbit.exe.bak");
    std::fs::write(&target, b"live").expect("live");
    std::fs::write(&old, b"old").expect("old");
    std::fs::write(&bak, b"bak").expect("bak");

    cleanup_stale_update_artifacts(&target);

    assert!(target.exists());
    assert!(!old.exists());
    assert!(!bak.exists());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn classify_launch_error_maps_uac_and_os_codes() {
    assert_eq!(
        classify_launch_error(1223),
        InstallerLaunchError::ElevationDenied
    );
    assert_eq!(
        classify_launch_error(5),
        InstallerLaunchError::ElevationDenied
    );
    assert!(matches!(
        classify_launch_error(740),
        InstallerLaunchError::Failed {
            os_code: Some(740),
            ..
        }
    ));
    assert!(matches!(
        classify_launch_error(2),
        InstallerLaunchError::Failed {
            os_code: Some(2),
            ..
        }
    ));
    assert_eq!(
        classify_launch_error(0),
        InstallerLaunchError::Failed {
            os_code: Some(0),
            detail: UNKNOWN_SHELL_FAILURE_DETAIL.to_string(),
        }
    );
}

#[test]
fn default_staging_dir_is_under_orbit_config_dir() {
    let staging = default_staging_dir().expect("config dir resolves");
    assert!(staging.ends_with("updates"));
    assert_eq!(
        staging.parent().map(std::path::Path::to_path_buf),
        crate::config::OrbitConfig::config_dir()
    );
}

#[test]
fn relaunch_missing_executable_returns_io_error() {
    let missing = std::env::temp_dir().join("orbit-relaunch-missing-binary");
    assert!(matches!(relaunch(&missing), Err(UpdaterError::Io(_))));
}

#[tokio::test]
async fn fetch_release_notes_single_version_tag_returns_body() {
    let tag_json = serde_json::json!({
        "tag_name": "v0.21.0",
        "body": "  ## Highlights\n- What's New tab  ",
        "assets": []
    })
    .to_string();

    let base_url = spawn_mock_http_server(vec![(
        "/repos/vantoan1511/orbit/releases/tags/v0.21.0".to_string(),
        tag_json.into_bytes(),
        None,
    )])
    .await;

    let notes = fetch_release_notes_for_version_with_base_url("0.21.0", None, &base_url)
        .await
        .expect("fetch succeeds");
    assert_eq!(notes.as_deref(), Some("## Highlights\n- What's New tab"));
}

#[tokio::test]
async fn fetch_release_notes_multi_version_upgrade_aggregates_releases() {
    let list_json = serde_json::json!([
        {
            "tag_name": "v0.21.0",
            "body": "- Added What's New tab",
            "assets": []
        },
        {
            "tag_name": "v0.20.1",
            "body": "- Fixed table scroll",
            "assets": []
        },
        {
            "tag_name": "v0.20.0",
            "body": "- Old release",
            "assets": []
        }
    ])
    .to_string();

    let base_url = spawn_mock_http_server(vec![(
        "/repos/vantoan1511/orbit/releases?per_page=100".to_string(),
        list_json.into_bytes(),
        None,
    )])
    .await;

    let notes =
        fetch_release_notes_for_version_with_base_url("0.21.0", Some("0.20.0"), &base_url)
            .await
            .expect("fetch succeeds")
            .expect("aggregated notes");
    assert!(notes.contains("## Release v0.21.0"));
    assert!(notes.contains("- Added What's New tab"));
    assert!(notes.contains("## Release v0.20.1"));
    assert!(notes.contains("- Fixed table scroll"));
    assert!(!notes.contains("v0.20.0"));
}

#[tokio::test]
async fn fetch_release_notes_falls_back_to_none_on_404_or_empty_body() {
    let empty_json = serde_json::json!({
        "tag_name": "v0.21.0",
        "body": "   ",
        "assets": []
    })
    .to_string();

    let base_url = spawn_mock_http_server(vec![(
        "/repos/vantoan1511/orbit/releases/tags/v0.21.0".to_string(),
        empty_json.into_bytes(),
        None,
    )])
    .await;

    let empty = fetch_release_notes_for_version_with_base_url("0.21.0", None, &base_url)
        .await
        .expect("empty body returns Ok(None)");
    assert_eq!(empty, None);

    let missing = fetch_release_notes_for_version_with_base_url("0.99.0", None, &base_url)
        .await
        .expect("404 returns Ok(None)");
    assert_eq!(missing, None);
}

#[tokio::test]
async fn fetch_release_notes_normalizes_uppercase_v_and_rejects_double_vv() {
    let tag_json = serde_json::json!({
        "tag_name": "v0.21.0",
        "body": "Normalized notes",
        "assets": []
    })
    .to_string();

    let base_url = spawn_mock_http_server(vec![(
        "/repos/vantoan1511/orbit/releases/tags/v0.21.0".to_string(),
        tag_json.into_bytes(),
        None,
    )])
    .await;

    let upper = fetch_release_notes_for_version_with_base_url("V0.21.0", None, &base_url)
        .await
        .expect("uppercase V succeeds");
    assert_eq!(upper.as_deref(), Some("Normalized notes"));

    let double_v = fetch_release_notes_for_version_with_base_url("vv0.21.0", None, &base_url)
        .await
        .expect("double vv rejected cleanly");
    assert_eq!(double_v, None);
}

#[derive(Clone)]
struct MockHttpRoute {
    method: Option<String>,
    path: String,
    status: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

async fn spawn_mock_http_routes(routes: Vec<MockHttpRoute>) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    let routes = std::sync::Arc::new(routes);

    tokio::spawn(async move {
        for _ in 0..16 {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let routes = routes.clone();
            tokio::spawn(async move {
                let mut buf = [0u8; 2048];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let mut parts = req
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .split_whitespace();
                let method = parts.next().unwrap_or("GET");
                let path = parts.next().unwrap_or("/");

                if let Some(route) = routes.iter().find(|r| {
                    r.path == path
                        && r.method
                            .as_deref()
                            .is_none_or(|m| m.eq_ignore_ascii_case(method))
                }) {
                    let mut header = format!("HTTP/1.1 {}\r\n", route.status);
                    for (k, v) in &route.headers {
                        header.push_str(&format!("{k}: {v}\r\n"));
                    }
                    header.push_str(&format!(
                        "Content-Length: {}\r\nConnection: close\r\n\r\n",
                        route.body.len()
                    ));
                    let _ = socket.write_all(header.as_bytes()).await;
                    if !method.eq_ignore_ascii_case("HEAD") {
                        let _ = socket.write_all(&route.body).await;
                    }
                } else {
                    let _ = socket
                        .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                        .await;
                }
            });
        }
    });

    format!("http://{addr}")
}

#[test]
fn parse_release_tag_from_location_handles_absolute_relative_and_query_urls() {
    assert_eq!(
        parse_release_tag_from_location("https://github.com/vantoan1511/orbit/releases/tag/v1.2.0"),
        Some("v1.2.0".to_string())
    );
    assert_eq!(
        parse_release_tag_from_location("/vantoan1511/orbit/releases/tag/v1.2.3/"),
        Some("v1.2.3".to_string())
    );
    assert_eq!(
        parse_release_tag_from_location(
            "https://github.com/vantoan1511/orbit/releases/tag/v1.2.0?utm_source=test#top"
        ),
        Some("v1.2.0".to_string())
    );
    assert_eq!(
        parse_release_tag_from_location("https://github.com/vantoan1511/orbit/releases"),
        None
    );
    assert_eq!(
        parse_release_tag_from_location("https://github.com/vantoan1511/orbit/releases/tag/"),
        None
    );
}

#[tokio::test]
async fn check_for_update_uses_web_redirect_and_sha256sums_even_when_api_returns_403() {
    let sha = "a".repeat(64);
    let sums = format!(
        "{sha}  orbit-native-1.2.0-windows-x64-setup.exe\n{sha}  orbit-1.2.0-linux-x64\n"
    );

    let web_base = spawn_mock_http_routes(vec![
        MockHttpRoute {
            method: Some("HEAD".to_string()),
            path: "/vantoan1511/orbit/releases/latest".to_string(),
            status: "302 Found".to_string(),
            headers: vec![(
                "Location".to_string(),
                "https://github.com/vantoan1511/orbit/releases/tag/v1.2.0".to_string(),
            )],
            body: Vec::new(),
        },
        MockHttpRoute {
            method: Some("GET".to_string()),
            path: "/vantoan1511/orbit/releases/download/v1.2.0/SHA256SUMS.txt".to_string(),
            status: "200 OK".to_string(),
            headers: Vec::new(),
            body: sums.into_bytes(),
        },
    ])
    .await;

    let api_base = spawn_mock_http_routes(vec![MockHttpRoute {
        method: None,
        path: "/repos/vantoan1511/orbit/releases/latest".to_string(),
        status: "403 Forbidden".to_string(),
        headers: Vec::new(),
        body: b"rate limit exceeded".to_vec(),
    }])
    .await;

    let (candidate, has_update) = check_for_update_with_endpoints(
        "1.0.0",
        Platform::WindowsX64,
        &web_base,
        &api_base,
    )
    .await
    .expect("web discovery succeeds despite API 403")
    .expect("update candidate present");

    assert!(has_update);
    assert_eq!(candidate.version, "1.2.0");
    assert_eq!(candidate.tag_name, "v1.2.0");
    assert_eq!(candidate.asset_name, "orbit-native-1.2.0-windows-x64-setup.exe");
    assert!(is_trusted_update_url(&candidate.download_url));
    assert_eq!(
        candidate.download_url,
        "https://github.com/vantoan1511/orbit/releases/download/v1.2.0/orbit-native-1.2.0-windows-x64-setup.exe"
    );
    assert_eq!(
        candidate.checksum_url.as_deref(),
        Some("https://github.com/vantoan1511/orbit/releases/download/v1.2.0/SHA256SUMS.txt")
    );
}

#[tokio::test]
async fn check_for_update_short_circuits_up_to_date_after_redirect() {
    let web_base = spawn_mock_http_routes(vec![MockHttpRoute {
        method: Some("HEAD".to_string()),
        path: "/vantoan1511/orbit/releases/latest".to_string(),
        status: "302 Found".to_string(),
        headers: vec![(
            "Location".to_string(),
            "https://github.com/vantoan1511/orbit/releases/tag/v1.0.0".to_string(),
        )],
        body: Vec::new(),
    }])
    .await;

    let api_base = spawn_mock_http_routes(vec![MockHttpRoute {
        method: None,
        path: "/repos/vantoan1511/orbit/releases/latest".to_string(),
        status: "403 Forbidden".to_string(),
        headers: Vec::new(),
        body: b"rate limit exceeded".to_vec(),
    }])
    .await;

    let res = check_for_update_with_endpoints(
        "1.0.0",
        Platform::WindowsX64,
        &web_base,
        &api_base,
    )
    .await
    .expect("up to date short-circuits cleanly");
    assert_eq!(res, None);
}

#[tokio::test]
async fn check_for_update_falls_back_to_api_when_sha256sums_missing() {
    let web_base = spawn_mock_http_routes(vec![MockHttpRoute {
        method: Some("HEAD".to_string()),
        path: "/vantoan1511/orbit/releases/latest".to_string(),
        status: "302 Found".to_string(),
        headers: vec![(
            "Location".to_string(),
            "https://github.com/vantoan1511/orbit/releases/tag/v1.2.0".to_string(),
        )],
        body: Vec::new(),
    }])
    .await;

    let api_json = serde_json::json!({
        "tag_name": "v1.2.0",
        "body": "API fallback release",
        "assets": [
            {
                "name": "orbit-native-1.2.0-windows-x64-setup.exe",
                "browser_download_url": "https://github.com/vantoan1511/orbit/releases/download/v1.2.0/orbit-native-1.2.0-windows-x64-setup.exe",
                "size": 2048
            }
        ]
    })
    .to_string();

    let api_base = spawn_mock_http_routes(vec![MockHttpRoute {
        method: Some("GET".to_string()),
        path: "/repos/vantoan1511/orbit/releases/latest".to_string(),
        status: "200 OK".to_string(),
        headers: Vec::new(),
        body: api_json.into_bytes(),
    }])
    .await;

    let (candidate, has_update) = check_for_update_with_endpoints(
        "1.0.0",
        Platform::WindowsX64,
        &web_base,
        &api_base,
    )
    .await
    .expect("falls back to API")
    .expect("candidate from API");

    assert!(has_update);
    assert_eq!(candidate.version, "1.2.0");
    assert_eq!(candidate.asset_name, "orbit-native-1.2.0-windows-x64-setup.exe");
}

#[tokio::test]
async fn check_for_update_returns_http_error_when_web_and_api_both_fail_with_403() {
    let web_base = spawn_mock_http_routes(vec![MockHttpRoute {
        method: None,
        path: "/vantoan1511/orbit/releases/latest".to_string(),
        status: "503 Service Unavailable".to_string(),
        headers: Vec::new(),
        body: Vec::new(),
    }])
    .await;

    let api_base = spawn_mock_http_routes(vec![MockHttpRoute {
        method: None,
        path: "/repos/vantoan1511/orbit/releases/latest".to_string(),
        status: "403 Forbidden".to_string(),
        headers: Vec::new(),
        body: b"API rate limit exceeded".to_vec(),
    }])
    .await;

    let err = check_for_update_with_endpoints(
        "1.0.0",
        Platform::WindowsX64,
        &web_base,
        &api_base,
    )
    .await
    .expect_err("must return error when both web and API fail");

    match err {
        UpdaterError::Http(msg) => assert!(msg.contains("403"), "expected 403 in error: {msg}"),
        other => panic!("expected UpdaterError::Http, got {other:?}"),
    }
}

#[test]
fn trusted_update_url_and_request_reject_traversal_and_invalid_versions() {
    for url in [
        "https://github.com/vantoan1511/orbit/releases/download/../../../../attacker/evil/releases/download/v1.0.0/orbit.exe",
        "https://github.com/vantoan1511/orbit/releases/download/v0.20.9/../../v1.0.0/orbit.exe",
        "https://github.com/vantoan1511/orbit/releases/download/v1.0.0/./orbit.exe",
        "https://github.com/vantoan1511/orbit/releases/download/v1.0.0%2f..%2f..%2fv1.0.0/orbit.exe",
        "https://github.com/vantoan1511/orbit/releases/download/v1.0.0%2e/orbit.exe",
        "https://github.com/vantoan1511/orbit/releases/download/v1.0.0\\..\\orbit.exe",
        "https://github.com/vantoan1511/orbit/releases/download/v1.0.0/orbit.exe?foo=bar",
        "https://github.com/vantoan1511/orbit/releases/download/v1.0.0/orbit.exe#frag",
        "https://github.com/vantoan1511/orbit/releases/download/v1.0.0/extra/orbit.exe",
        "https://user:pass@github.com/vantoan1511/orbit/releases/download/v1.0.0/orbit.exe",
        "https://github.com:443/vantoan1511/orbit/releases/download/v1.0.0/orbit.exe",
    ] {
        assert!(!is_trusted_update_url(url), "expected rejected URL: {url}");
        assert_eq!(extract_release_tag_from_url(url), None, "tag leaked for {url}");
    }

    assert!(matches!(
        validate_update_request(
            "0.20.3",
            "0.20.9",
            "https://github.com/vantoan1511/orbit/releases/download/v0.20.9/../../v1.0.0/orbit.exe",
        ),
        Err(UpdaterError::UntrustedUrl(_))
    ));

    assert!(matches!(
        validate_update_target("0.20.3", "not-a-semver"),
        Err(UpdaterError::InvalidVersion(_))
    ));
}

#[test]
fn resolve_install_channel_prefers_env_override_and_falls_back_to_package_identity() {
    assert_eq!(
        resolve_install_channel(Some("ms-store"), false),
        InstallChannel::MicrosoftStore
    );
    assert_eq!(
        resolve_install_channel(Some("Microsoft-Store"), false),
        InstallChannel::MicrosoftStore
    );
    assert_eq!(
        resolve_install_channel(Some("  store  "), false),
        InstallChannel::MicrosoftStore
    );
    assert_eq!(
        resolve_install_channel(Some("standalone"), true),
        InstallChannel::Standalone
    );
    assert_eq!(
        resolve_install_channel(Some(""), true),
        InstallChannel::MicrosoftStore
    );
    assert_eq!(
        resolve_install_channel(Some("unknown-channel"), true),
        InstallChannel::MicrosoftStore
    );
    assert_eq!(
        resolve_install_channel(None, true),
        InstallChannel::MicrosoftStore
    );
    assert_eq!(
        resolve_install_channel(None, false),
        InstallChannel::Standalone
    );
    assert!(InstallChannel::MicrosoftStore.is_store_managed());
    assert!(!InstallChannel::Standalone.is_store_managed());
}

#[test]
fn microsoft_store_uri_uses_pdp_for_valid_product_id_and_falls_back_to_updates() {
    assert_eq!(
        microsoft_store_uri(Some("9NBLGGH4NNS1")),
        "ms-windows-store://pdp/?productid=9NBLGGH4NNS1"
    );
    assert_eq!(
        microsoft_store_uri(Some("  9NBLGGH4NNS1  ")),
        "ms-windows-store://pdp/?productid=9NBLGGH4NNS1"
    );
    assert_eq!(
        microsoft_store_uri(None),
        MICROSOFT_STORE_UPDATES_URI
    );
    assert_eq!(
        microsoft_store_uri(Some("")),
        MICROSOFT_STORE_UPDATES_URI
    );
    assert_eq!(
        microsoft_store_uri(Some("   ")),
        MICROSOFT_STORE_UPDATES_URI
    );
    assert_eq!(
        microsoft_store_uri(Some("bad/id?x=1")),
        MICROSOFT_STORE_UPDATES_URI
    );
}

#[test]
fn select_platform_asset_ignores_msix_artifacts() {
    let assets = vec![
        asset(
            "orbit-native-1.2.0-windows-x64.msix",
            "https://example.com/orbit.msix",
        ),
        asset(
            "orbit-native-1.2.0-windows-x64.msixbundle",
            "https://example.com/orbit.msixbundle",
        ),
        asset(
            "orbit-native-1.2.0-windows-x64.msixupload",
            "https://example.com/orbit.msixupload",
        ),
    ];
    let v1 = semver::Version::new(1, 2, 0);
    assert!(select_platform_asset(&assets, Platform::WindowsX64, &v1).is_none());
}

#[test]
fn select_platform_asset_macos_prefers_dmg_and_falls_back_to_raw_binary() {
    let v1 = semver::Version::new(1, 3, 0);

    let with_dmg = vec![
        asset(
            "orbit-1.3.0-macos-arm64.dmg.sha256",
            "https://example.com/mac-arm64.dmg.sha256",
        ),
        asset(
            "orbit-1.3.0-macos-arm64",
            "https://example.com/mac-arm64-bin",
        ),
        asset(
            "orbit-1.3.0-macos-arm64.dmg",
            "https://example.com/mac-arm64.dmg",
        ),
        asset(
            "orbit-1.3.0-macos-x64.dmg.sha256",
            "https://example.com/mac-x64.dmg.sha256",
        ),
        asset("orbit-1.3.0-macos-x64", "https://example.com/mac-x64-bin"),
        asset(
            "orbit-1.3.0-macos-x64.dmg",
            "https://example.com/mac-x64.dmg",
        ),
    ];

    let (arm_dmg, arm_kind) =
        select_platform_asset(&with_dmg, Platform::MacosArm64, &v1).expect("arm64 dmg");
    assert_eq!(arm_dmg.name, "orbit-1.3.0-macos-arm64.dmg");
    assert_eq!(arm_kind, UpdateArtifactKind::Installer);

    let (x64_dmg, x64_kind) =
        select_platform_asset(&with_dmg, Platform::MacosX64, &v1).expect("x64 dmg");
    assert_eq!(x64_dmg.name, "orbit-1.3.0-macos-x64.dmg");
    assert_eq!(x64_kind, UpdateArtifactKind::Installer);

    let raw_only = vec![
        asset(
            "orbit-1.3.0-macos-arm64",
            "https://example.com/mac-arm64-bin",
        ),
        asset("orbit-1.3.0-macos-x64", "https://example.com/mac-x64-bin"),
    ];

    let (arm_bin, arm_bin_kind) =
        select_platform_asset(&raw_only, Platform::MacosArm64, &v1).expect("arm64 bin");
    assert_eq!(arm_bin.name, "orbit-1.3.0-macos-arm64");
    assert_eq!(arm_bin_kind, UpdateArtifactKind::Binary);

    let (x64_bin, x64_bin_kind) =
        select_platform_asset(&raw_only, Platform::MacosX64, &v1).expect("x64 bin");
    assert_eq!(x64_bin.name, "orbit-1.3.0-macos-x64");
    assert_eq!(x64_bin_kind, UpdateArtifactKind::Binary);
}

#[test]
fn evaluate_github_release_selects_macos_dmg_with_sha256sums() {
    let release = GithubReleaseItem {
        tag_name: Some("v1.3.0".to_string()),
        body: Some("macOS DMG release".to_string()),
        assets: vec![
            asset(
                "orbit-1.3.0-macos-arm64.dmg",
                "https://github.com/vantoan1511/orbit/releases/download/v1.3.0/orbit-1.3.0-macos-arm64.dmg",
            ),
            asset(
                "SHA256SUMS.txt",
                "https://github.com/vantoan1511/orbit/releases/download/v1.3.0/SHA256SUMS.txt",
            ),
        ],
        ..Default::default()
    };

    let (candidate, has_update) =
        evaluate_github_release(&release, "1.2.1", Platform::MacosArm64).expect("mac candidate");
    assert!(has_update);
    assert_eq!(candidate.version, "1.3.0");
    assert_eq!(candidate.asset_name, "orbit-1.3.0-macos-arm64.dmg");
    assert_eq!(candidate.artifact_kind, UpdateArtifactKind::Installer);
    assert_eq!(
        candidate.checksum_url.as_deref(),
        Some("https://github.com/vantoan1511/orbit/releases/download/v1.3.0/SHA256SUMS.txt")
    );
}

#[test]
fn macos_launch_spec_uses_open_for_dmg_pkg_app_and_direct_for_binary() {
    use std::ffi::OsString;
    use std::path::Path;

    for path in [
        "/tmp/orbit-1.3.0-macos-arm64.dmg",
        "/tmp/ORBIT-1.3.0-MACOS-ARM64.DMG",
        "/tmp/Orbit.pkg",
        "/tmp/Orbit.app",
    ] {
        let (program, args) = launcher::macos_launch_spec(Path::new(path));
        assert_eq!(program, OsString::from("/usr/bin/open"), "for {path}");
        assert_eq!(args, vec![OsString::from(path)], "for {path}");
    }

    let raw_bin = "/tmp/orbit-1.3.0-macos-arm64";
    let (program, args) = launcher::macos_launch_spec(Path::new(raw_bin));
    assert_eq!(program, OsString::from(raw_bin));
    assert!(args.is_empty());
}
