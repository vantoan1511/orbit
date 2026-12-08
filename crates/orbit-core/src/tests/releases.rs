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
