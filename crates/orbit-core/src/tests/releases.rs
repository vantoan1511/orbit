use super::*;

#[test]
fn test_parse_latest_release_detects_newer_semver_and_strips_v_prefix() {
    let release = GithubLatestRelease {
        tag_name: Some("v0.21.0".to_string()),
        name: Some("Orbit v0.21.0".to_string()),
        html_url: Some("https://github.com/vantoan1511/orbit/releases/tag/v0.21.0".to_string()),
        draft: false,
        prerelease: false,
    };

    let info = parse_latest_release("0.20.3", &release).expect("newer release should be detected");

    assert_eq!(
        info,
        ReleaseUpdateInfo {
            version: "0.21.0".to_string(),
            tag_name: "v0.21.0".to_string(),
            html_url: "https://github.com/vantoan1511/orbit/releases/tag/v0.21.0".to_string(),
            title: Some("Orbit v0.21.0".to_string()),
        }
    );
}

#[test]
fn test_parse_latest_release_ignores_same_or_older_version() {
    let same = GithubLatestRelease {
        tag_name: Some("v0.20.3".to_string()),
        name: Some("Orbit v0.20.3".to_string()),
        html_url: Some("https://github.com/vantoan1511/orbit/releases/tag/v0.20.3".to_string()),
        draft: false,
        prerelease: false,
    };
    assert_eq!(parse_latest_release("0.20.3", &same), None);

    let older = GithubLatestRelease {
        tag_name: Some("v0.19.9".to_string()),
        name: None,
        html_url: None,
        draft: false,
        prerelease: false,
    };
    assert_eq!(parse_latest_release("0.20.3", &older), None);
}

#[test]
fn test_parse_latest_release_ignores_draft_and_prerelease() {
    let draft = GithubLatestRelease {
        tag_name: Some("v0.21.0".to_string()),
        name: None,
        html_url: None,
        draft: true,
        prerelease: false,
    };
    assert_eq!(parse_latest_release("0.20.3", &draft), None);

    let prerelease = GithubLatestRelease {
        tag_name: Some("v0.21.0".to_string()),
        name: None,
        html_url: None,
        draft: false,
        prerelease: true,
    };
    assert_eq!(parse_latest_release("0.20.3", &prerelease), None);
}

#[test]
fn test_parse_latest_release_rejects_invalid_tags() {
    let nightly = GithubLatestRelease {
        tag_name: Some("nightly".to_string()),
        name: None,
        html_url: None,
        draft: false,
        prerelease: false,
    };
    assert_eq!(parse_latest_release("0.20.3", &nightly), None);

    let missing_tag = GithubLatestRelease {
        tag_name: None,
        name: None,
        html_url: None,
        draft: false,
        prerelease: false,
    };
    assert_eq!(parse_latest_release("0.20.3", &missing_tag), None);
}

#[test]
fn test_evaluate_bridge_policy_requires_bridge_below_0_20_9_for_1_0_0_and_above() {
    let expected = Some(UpdateBridgeDecision::RequireBridge {
        bridge_tag: BRIDGE_TAG,
    });
    assert_eq!(evaluate_bridge_policy("0.20.3", "1.0.0"), expected);
    assert_eq!(evaluate_bridge_policy("0.20.8", "1.0.0"), expected);
    assert_eq!(evaluate_bridge_policy("0.20.3", "1.0.0-rc.1"), expected);
    assert_eq!(evaluate_bridge_policy("0.20.3", "2.0.0"), expected);
    assert_eq!(evaluate_bridge_policy("v0.20.8", "v1.0.0"), expected);
}

#[test]
fn test_evaluate_bridge_policy_allows_direct_for_bridge_or_pre_1_0_0() {
    let allow = Some(UpdateBridgeDecision::AllowDirect);
    assert_eq!(evaluate_bridge_policy("0.20.9", "1.0.0"), allow);
    assert_eq!(evaluate_bridge_policy("0.20.10", "1.0.0"), allow);
    assert_eq!(evaluate_bridge_policy("1.0.0", "1.1.0"), allow);
    assert_eq!(evaluate_bridge_policy("0.20.3", "0.20.9"), allow);
    assert_eq!(evaluate_bridge_policy("0.20.3", "0.20.8"), allow);
    assert_eq!(evaluate_bridge_policy("nightly", "1.0.0"), None);
    assert_eq!(evaluate_bridge_policy("0.20.3", "nightly"), None);
}

#[test]
fn test_resolve_release_with_bridge_redirects_or_suppresses_when_bridge_missing() {
    let v1_release = GithubLatestRelease {
        tag_name: Some("v1.0.0".to_string()),
        name: Some("Orbit v1.0.0".to_string()),
        html_url: Some("https://github.com/vantoan1511/orbit/releases/tag/v1.0.0".to_string()),
        draft: false,
        prerelease: false,
    };
    let bridge_release = GithubLatestRelease {
        tag_name: Some("v0.20.9".to_string()),
        name: Some("Orbit v0.20.9".to_string()),
        html_url: Some("https://github.com/vantoan1511/orbit/releases/tag/v0.20.9".to_string()),
        draft: false,
        prerelease: false,
    };

    let redirected =
        resolve_release_with_bridge("0.20.3", &v1_release, Some(&bridge_release))
            .expect("below-bridge client should redirect to v0.20.9");
    assert_eq!(redirected.version, "0.20.9");
    assert_eq!(redirected.tag_name, "v0.20.9");

    assert_eq!(
        resolve_release_with_bridge("0.20.3", &v1_release, None),
        None,
        "below-bridge client must suppress v1.0.0 when bridge release is unavailable"
    );

    let direct = resolve_release_with_bridge("0.20.9", &v1_release, None)
        .expect("bridge client should resolve v1.0.0 directly");
    assert_eq!(direct.version, "1.0.0");
    assert_eq!(direct.tag_name, "v1.0.0");
}

#[test]
fn test_prepend_bridge_notice_formats_and_is_idempotent() {
    assert_eq!(prepend_bridge_notice(None), BRIDGE_UPGRADE_NOTICE);
    assert_eq!(
        prepend_bridge_notice(Some("   ".to_string())),
        BRIDGE_UPGRADE_NOTICE
    );

    let combined = prepend_bridge_notice(Some("## Release v0.20.9\n\nNotes".to_string()));
    assert_eq!(
        combined,
        format!("{BRIDGE_UPGRADE_NOTICE}\n\n## Release v0.20.9\n\nNotes")
    );
    assert_eq!(prepend_bridge_notice(Some(combined.clone())), combined);
}
