use std::cmp::Ordering;
use std::time::Duration;

use crate::releases::{
    ORBIT_GITHUB_REPO, UpdateBridgeDecision, evaluate_bridge_policy, parse_semver,
    prepend_bridge_notice,
};

use super::checksum::parse_sha256_manifest_entries;
use super::types::{
    GithubReleaseAsset, GithubReleaseItem, Platform, TRUSTED_DOWNLOAD_PREFIX, UpdateArtifactKind,
    UpdateCandidate, UpdaterError,
};

const GITHUB_WEB_BASE_URL: &str = "https://github.com";
const GITHUB_API_BASE_URL: &str = "https://api.github.com";
const RELEASE_CHECK_TIMEOUT_SECS: u64 = 5;
pub(crate) const USER_AGENT: &str = "orbit-engine";

/// Extracts the release tag from a GitHub `/releases/latest` `Location` header
/// (supports absolute URLs, relative paths, trailing slashes, and query/fragment suffixes).
pub fn parse_release_tag_from_location(location: &str) -> Option<String> {
    let without_suffix = location.split(['?', '#']).next()?.trim_end_matches('/');
    let (_, tag) = without_suffix.rsplit_once("/releases/tag/")?;
    if tag.is_empty() || tag.contains('/') {
        return None;
    }
    Some(tag.to_string())
}

fn is_ignored_auxiliary_asset(name: &str) -> bool {
    name.ends_with(".sha256")
        || name.ends_with(".sig")
        || name.ends_with(".zip")
        || name.ends_with(".msi")
        || name.ends_with(".msix")
        || name.ends_with(".msixbundle")
        || name.ends_with(".msixupload")
}

fn find_legacy_windows_installer(assets: &[GithubReleaseAsset]) -> Option<&GithubReleaseAsset> {
    assets.iter().find(|asset| {
        let name = asset.name.as_str();
        (name.ends_with("_setup.exe") || (name.starts_with("Orbit_") && name.ends_with(".exe")))
            && !is_ignored_auxiliary_asset(name)
    })
}

fn find_macos_asset<'a>(
    assets: &'a [GithubReleaseAsset],
    arch_suffix: &str,
) -> Option<(&'a GithubReleaseAsset, UpdateArtifactKind)> {
    let dmg_suffix = format!("-macos-{arch_suffix}.dmg");
    if let Some(dmg) = assets.iter().find(|asset| {
        asset.name.starts_with("orbit-")
            && asset.name.ends_with(&dmg_suffix)
            && !is_ignored_auxiliary_asset(&asset.name)
    }) {
        return Some((dmg, UpdateArtifactKind::Installer));
    }

    let bin_suffix = format!("-macos-{arch_suffix}");
    assets
        .iter()
        .find(|asset| {
            asset.name.starts_with("orbit-")
                && asset.name.ends_with(&bin_suffix)
                && !is_ignored_auxiliary_asset(&asset.name)
        })
        .map(|asset| (asset, UpdateArtifactKind::Binary))
}

/// Selects the best release asset for `platform` and `target_version`.
pub fn select_platform_asset<'a>(
    assets: &'a [GithubReleaseAsset],
    platform: Platform,
    target_version: &semver::Version,
) -> Option<(&'a GithubReleaseAsset, UpdateArtifactKind)> {
    match platform {
        Platform::WindowsX64 => {
            if target_version.major >= 1 {
                if let Some(native_installer) = assets.iter().find(|asset| {
                    asset.name.starts_with("orbit-native-")
                        && asset.name.ends_with(".exe")
                        && !is_ignored_auxiliary_asset(&asset.name)
                }) {
                    return Some((native_installer, UpdateArtifactKind::Installer));
                }
                if let Some(standalone_bin) = assets.iter().find(|asset| {
                    asset.name.starts_with("orbit-")
                        && (asset.name.ends_with("-windows-x64-portable.exe")
                            || asset.name.ends_with("-windows-x64.exe"))
                        && !asset.name.contains("setup")
                        && !is_ignored_auxiliary_asset(&asset.name)
                }) {
                    return Some((standalone_bin, UpdateArtifactKind::Binary));
                }
            }
            find_legacy_windows_installer(assets)
                .map(|asset| (asset, UpdateArtifactKind::Installer))
        }
        Platform::MacosArm64 => find_macos_asset(assets, "arm64"),
        Platform::MacosX64 => find_macos_asset(assets, "x64"),
        Platform::LinuxX64 => assets
            .iter()
            .find(|asset| {
                asset.name.starts_with("orbit-")
                    && asset.name.ends_with("-linux-x64")
                    && !is_ignored_auxiliary_asset(&asset.name)
            })
            .map(|asset| (asset, UpdateArtifactKind::Binary)),
    }
}

/// Finds a checksum asset for `asset_name`, preferring `<asset_name>.sha256` over
/// `SHA256SUMS.txt` or `checksums.txt`.
pub fn find_checksum_asset<'a>(
    assets: &'a [GithubReleaseAsset],
    asset_name: &str,
) -> Option<&'a GithubReleaseAsset> {
    let per_asset = format!("{asset_name}.sha256");
    if let Some(exact) = assets.iter().find(|asset| asset.name == per_asset) {
        return Some(exact);
    }
    assets
        .iter()
        .find(|asset| asset.name == "SHA256SUMS.txt" || asset.name == "checksums.txt")
}

/// Evaluates a single GitHub release against `current_version` and `platform`.
/// Returns `(UpdateCandidate, has_update)` or `None` if draft/prerelease, invalid semver,
/// blocked by the mandatory `v0.20.9` bridge policy, or missing a matching platform asset.
pub fn evaluate_github_release(
    release: &GithubReleaseItem,
    current_version: &str,
    platform: Platform,
) -> Option<(UpdateCandidate, bool)> {
    if release.draft || release.prerelease {
        return None;
    }

    let tag = release.tag_name.as_deref()?.trim();
    let target_sem = parse_semver(tag)?;
    if !target_sem.pre.is_empty() {
        return None;
    }
    let current_sem = parse_semver(current_version)?;

    if matches!(
        evaluate_bridge_policy(current_version, tag),
        Some(UpdateBridgeDecision::RequireBridge { .. })
    ) {
        return None;
    }

    let (asset, artifact_kind) = select_platform_asset(&release.assets, platform, &target_sem)?;
    let checksum_url = find_checksum_asset(&release.assets, &asset.name)
        .map(|checksum| checksum.browser_download_url.clone());

    let has_update = target_sem.cmp_precedence(&current_sem) == Ordering::Greater;
    let candidate = UpdateCandidate {
        version: target_sem.to_string(),
        tag_name: tag.to_string(),
        asset_name: asset.name.clone(),
        download_url: asset.browser_download_url.clone(),
        checksum_url,
        expected_size: asset.size,
        artifact_kind,
        release_notes: release.body.clone(),
    };

    Some((candidate, has_update))
}

/// Aggregates release notes for all versions strictly greater than `current_version`
/// and up to `target_version`, sorted in descending semver order.
pub fn aggregate_release_notes(
    releases: &[GithubReleaseItem],
    target_version: &str,
    current_version: &str,
) -> Option<String> {
    let target_sem = parse_semver(target_version)?;
    let current_sem = parse_semver(current_version)?;

    let mut matching_releases: Vec<(semver::Version, &str, &Option<String>)> = releases
        .iter()
        .filter_map(|release| {
            if release.draft || release.prerelease {
                return None;
            }
            let tag = release.tag_name.as_deref()?.trim();
            let release_sem = parse_semver(tag)?;
            if !release_sem.pre.is_empty() {
                return None;
            }
            if release_sem.cmp_precedence(&current_sem) == Ordering::Greater
                && release_sem.cmp_precedence(&target_sem) != Ordering::Greater
            {
                Some((release_sem, tag, &release.body))
            } else {
                None
            }
        })
        .collect();

    if matching_releases.is_empty() {
        return None;
    }

    matching_releases.sort_by(|a, b| b.0.cmp_precedence(&a.0));

    let mut combined_notes = String::new();
    for (_, tag, body) in matching_releases {
        let body_text = body
            .as_deref()
            .map(str::trim)
            .filter(|b| !b.is_empty())
            .unwrap_or("_No release notes provided._");

        if !combined_notes.is_empty() {
            combined_notes.push_str("\n\n");
        }
        combined_notes.push_str(&format!("## Release {tag}\n\n{body_text}"));
    }

    Some(combined_notes)
}

async fn fetch_release_item_by_url_strict(
    client: &reqwest::Client,
    url: &str,
) -> Result<GithubReleaseItem, UpdaterError> {
    let resp = client
        .get(url)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
        .map_err(|err| {
            tracing::warn!(error = %err, url = %url, "Failed to connect to GitHub releases API");
            UpdaterError::Http(format!("Failed to connect to GitHub releases API: {err}"))
        })?;

    let status = resp.status();
    if status == reqwest::StatusCode::FORBIDDEN
        || status == reqwest::StatusCode::TOO_MANY_REQUESTS
    {
        tracing::warn!(status = %status, url = %url, "GitHub releases API rate limited");
        return Err(UpdaterError::Http(format!(
            "GitHub API rate limit exceeded (HTTP {status})"
        )));
    }
    if !status.is_success() {
        tracing::warn!(status = %status, url = %url, "GitHub releases API returned non-success status");
        return Err(UpdaterError::Http(format!(
            "GitHub releases API returned HTTP {status}"
        )));
    }

    resp.json::<GithubReleaseItem>().await.map_err(|err| {
        tracing::warn!(error = %err, url = %url, "Failed to parse GitHub release JSON");
        UpdaterError::Http(format!("Failed to parse GitHub release JSON: {err}"))
    })
}

async fn resolve_latest_tag_via_web_redirect(web_base_url: &str) -> Option<String> {
    let no_redirect_client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(RELEASE_CHECK_TIMEOUT_SECS))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .ok()?;

    let latest_url = format!(
        "{}/{ORBIT_GITHUB_REPO}/releases/latest",
        web_base_url.trim_end_matches('/')
    );
    let mut resp = no_redirect_client.head(&latest_url).send().await.ok()?;
    if resp.status() == reqwest::StatusCode::METHOD_NOT_ALLOWED {
        resp = no_redirect_client.get(&latest_url).send().await.ok()?;
    }

    if !resp.status().is_redirection() {
        tracing::warn!(
            status = %resp.status(),
            url = %latest_url,
            "GitHub web latest release redirect probe did not return a redirect"
        );
        return None;
    }

    let location = resp.headers().get(reqwest::header::LOCATION)?.to_str().ok()?;
    parse_release_tag_from_location(location)
}

async fn try_web_release_discovery(
    client: &reqwest::Client,
    current_version: &str,
    platform: Platform,
    web_base_url: &str,
    api_base_url: &str,
) -> Option<Option<(UpdateCandidate, bool)>> {
    let latest_tag = resolve_latest_tag_via_web_redirect(web_base_url).await?;
    let (effective_tag, is_bridge_redirect) = match evaluate_bridge_policy(current_version, &latest_tag) {
        Some(UpdateBridgeDecision::RequireBridge { bridge_tag }) => (bridge_tag.to_string(), true),
        _ => (latest_tag, false),
    };

    let target_sem = parse_semver(&effective_tag)?;
    let current_sem = parse_semver(current_version)?;
    if !target_sem.pre.is_empty() || target_sem.cmp_precedence(&current_sem) != Ordering::Greater {
        return Some(None);
    }

    let sums_url = format!(
        "{}/{ORBIT_GITHUB_REPO}/releases/download/{effective_tag}/SHA256SUMS.txt",
        web_base_url.trim_end_matches('/')
    );
    let resp = client.get(&sums_url).send().await.ok()?;
    if !resp.status().is_success() {
        tracing::warn!(
            status = %resp.status(),
            url = %sums_url,
            "SHA256SUMS.txt not available via web discovery; falling back to GitHub API"
        );
        return None;
    }
    let body = resp.text().await.ok()?;
    let entries = parse_sha256_manifest_entries(&body);
    if entries.is_empty() {
        return None;
    }

    let mut assets: Vec<GithubReleaseAsset> = entries
        .into_iter()
        .map(|(name, _)| GithubReleaseAsset {
            browser_download_url: format!("{TRUSTED_DOWNLOAD_PREFIX}{effective_tag}/{name}"),
            name,
            size: None,
        })
        .collect();
    assets.push(GithubReleaseAsset {
        name: "SHA256SUMS.txt".to_string(),
        browser_download_url: format!("{TRUSTED_DOWNLOAD_PREFIX}{effective_tag}/SHA256SUMS.txt"),
        size: None,
    });

    let release = GithubReleaseItem {
        tag_name: Some(effective_tag),
        body: None,
        draft: false,
        prerelease: false,
        assets,
    };

    let (mut candidate, has_update) = evaluate_github_release(&release, current_version, platform)?;
    if has_update
        && let Some(notes) = fetch_aggregated_release_notes(
            client,
            api_base_url.trim_end_matches('/'),
            &candidate.version,
            current_version,
        )
        .await
    {
        candidate.release_notes = Some(notes);
    }

    if is_bridge_redirect && has_update {
        candidate.release_notes = Some(prepend_bridge_notice(candidate.release_notes.take()));
    }

    Some(Some((candidate, has_update)))
}

async fn check_for_update_via_api(
    client: &reqwest::Client,
    current_version: &str,
    platform: Platform,
    api_base_url: &str,
) -> Result<Option<(UpdateCandidate, bool)>, UpdaterError> {
    let base = api_base_url.trim_end_matches('/');
    let latest_url = format!("{base}/repos/{ORBIT_GITHUB_REPO}/releases/latest");
    let latest_release = fetch_release_item_by_url_strict(client, &latest_url).await?;

    let decision = latest_release
        .tag_name
        .as_deref()
        .and_then(|tag| evaluate_bridge_policy(current_version, tag));

    let (release, is_bridge_redirect) = match decision {
        Some(UpdateBridgeDecision::RequireBridge { bridge_tag }) => {
            let bridge_url = format!("{base}/repos/{ORBIT_GITHUB_REPO}/releases/tags/{bridge_tag}");
            let bridge_release = fetch_release_item_by_url_strict(client, &bridge_url).await?;
            (bridge_release, true)
        }
        _ => (latest_release, false),
    };

    let Some((mut candidate, has_update)) =
        evaluate_github_release(&release, current_version, platform)
    else {
        return Ok(None);
    };

    if has_update
        && let Some(notes) =
            fetch_aggregated_release_notes(client, base, &candidate.version, current_version).await
    {
        candidate.release_notes = Some(notes);
    }

    if is_bridge_redirect && has_update {
        candidate.release_notes = Some(prepend_bridge_notice(candidate.release_notes.take()));
    }

    Ok(Some((candidate, has_update)))
}

async fn fetch_aggregated_release_notes(
    client: &reqwest::Client,
    api_base_url: &str,
    target_version: &str,
    current_version: &str,
) -> Option<String> {
    let list_url = format!(
        "{}/repos/{}/releases?per_page=100",
        api_base_url.trim_end_matches('/'),
        ORBIT_GITHUB_REPO
    );
    let resp = client
        .get(&list_url)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let releases = resp.json::<Vec<GithubReleaseItem>>().await.ok()?;
    aggregate_release_notes(&releases, target_version, current_version)
}

/// Checks for an update using GitHub web redirect + `SHA256SUMS.txt` as primary discovery
/// (unauthenticated, immune to `api.github.com` 60 req/hr rate limits), falling back to
/// `api_base_url` if web discovery fails or lacks a matching platform asset.
pub async fn check_for_update_with_endpoints(
    current_version: &str,
    platform: Platform,
    web_base_url: &str,
    api_base_url: &str,
) -> Result<Option<(UpdateCandidate, bool)>, UpdaterError> {
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(RELEASE_CHECK_TIMEOUT_SECS))
        .build()
        .map_err(|err| UpdaterError::Http(err.to_string()))?;

    if let Some(web_result) =
        try_web_release_discovery(&client, current_version, platform, web_base_url, api_base_url)
            .await
    {
        return Ok(web_result);
    }

    check_for_update_via_api(&client, current_version, platform, api_base_url).await
}

/// Checks for an update against `api_base_url` (injectable for tests), enforcing the
/// mandatory `v0.20.9` bridge policy and propagating HTTP/rate-limit errors.
pub async fn check_for_update_with_base_url(
    current_version: &str,
    platform: Platform,
    api_base_url: &str,
) -> Result<Option<(UpdateCandidate, bool)>, UpdaterError> {
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(RELEASE_CHECK_TIMEOUT_SECS))
        .build()
        .map_err(|err| UpdaterError::Http(err.to_string()))?;

    check_for_update_via_api(&client, current_version, platform, api_base_url).await
}

/// Checks GitHub Releases for an Orbit update matching the current OS/architecture.
pub async fn check_for_update(
    current_version: &str,
) -> Result<Option<(UpdateCandidate, bool)>, UpdaterError> {
    let Some(platform) = Platform::current() else {
        return Ok(None);
    };
    check_for_update_with_endpoints(
        current_version,
        platform,
        GITHUB_WEB_BASE_URL,
        GITHUB_API_BASE_URL,
    )
    .await
}

/// Fetches GitHub release notes for `current_version` against `api_base_url` (injectable for tests).
///
/// When `previous_version` is provided and strictly older than `current_version`, attempts to
/// aggregate release notes across all intermediate releases first, falling back to the single
/// release tag `v{current_version}`. Gracefully returns `Ok(None)` on 404, rate limits, empty
/// bodies, or network errors.
pub async fn fetch_release_notes_for_version_with_base_url(
    current_version: &str,
    previous_version: Option<&str>,
    api_base_url: &str,
) -> Result<Option<String>, UpdaterError> {
    let Some(current_sem) = parse_semver(current_version) else {
        return Ok(None);
    };
    let current_norm = current_sem.to_string();

    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(RELEASE_CHECK_TIMEOUT_SECS))
        .build()
        .map_err(|err| UpdaterError::Http(err.to_string()))?;

    let base = api_base_url.trim_end_matches('/');

    if let Some(prev_raw) = previous_version
        && let Some(prev_sem) = parse_semver(prev_raw)
        && current_sem.cmp_precedence(&prev_sem) == Ordering::Greater
    {
        let prev_norm = prev_sem.to_string();
        if let Some(notes) =
            fetch_aggregated_release_notes(&client, base, &current_norm, &prev_norm).await
        {
            return Ok(Some(notes));
        }
    }

    let tag_url = format!("{base}/repos/{ORBIT_GITHUB_REPO}/releases/tags/v{current_norm}");
    let Ok(release) = fetch_release_item_by_url_strict(&client, &tag_url).await else {
        return Ok(None);
    };

    let body = release
        .body
        .as_deref()
        .map(str::trim)
        .filter(|b| !b.is_empty())
        .map(ToString::to_string);
    Ok(body)
}

/// Fetches GitHub release notes for `current_version` (optionally aggregated from `previous_version`).
pub async fn fetch_release_notes_for_version(
    current_version: &str,
    previous_version: Option<&str>,
) -> Result<Option<String>, UpdaterError> {
    fetch_release_notes_for_version_with_base_url(
        current_version,
        previous_version,
        GITHUB_API_BASE_URL,
    )
    .await
}
