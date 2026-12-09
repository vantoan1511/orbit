use std::time::Duration;

use serde::{Deserialize, Serialize};

pub const ORBIT_GITHUB_REPO: &str = "vantoan1511/orbit";
pub const BRIDGE_VERSION: &str = "0.20.9";
pub const BRIDGE_TAG: &str = "v0.20.9";
pub const NATIVE_CUTOVER_VERSION: &str = "1.0.0";
pub const BRIDGE_UPGRADE_NOTICE: &str = "**Required Intermediate Update**: Orbit `v0.20.9` is a mandatory bridge release before upgrading to native Orbit `v1.0.0`. Please install `v0.20.9` first, then check for updates again to upgrade to `v1.0.0`.";

const RELEASE_CHECK_TIMEOUT_SECS: u64 = 5;
const USER_AGENT: &str = "orbit-desktop";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateBridgeDecision {
    AllowDirect,
    RequireBridge { bridge_tag: &'static str },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseUpdateInfo {
    pub version: String,
    pub tag_name: String,
    pub html_url: String,
    pub title: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GithubLatestRelease {
    pub tag_name: Option<String>,
    pub name: Option<String>,
    pub html_url: Option<String>,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
}

fn parse_semver_triplet(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    let without_pre = stripped.split_once('-').map_or(stripped, |(p, _)| p);
    let core = without_pre.split_once('+').map_or(without_pre, |(p, _)| p);
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

/// Evaluates whether upgrading from `current_version` to `target_version` requires
/// installing the mandatory `0.20.9` bridge release first.
pub fn evaluate_bridge_policy(
    current_version: &str,
    target_version: &str,
) -> Option<UpdateBridgeDecision> {
    let current = parse_semver_triplet(current_version)?;
    let target = parse_semver_triplet(target_version)?;
    let bridge = parse_semver_triplet(BRIDGE_VERSION)?;
    let cutover = parse_semver_triplet(NATIVE_CUTOVER_VERSION)?;

    if current < bridge && target >= cutover {
        Some(UpdateBridgeDecision::RequireBridge {
            bridge_tag: BRIDGE_TAG,
        })
    } else {
        Some(UpdateBridgeDecision::AllowDirect)
    }
}

/// Prepends the mandatory bridge notice to release notes (idempotent).
pub fn prepend_bridge_notice(notes: Option<String>) -> String {
    let Some(existing) = notes.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
        return BRIDGE_UPGRADE_NOTICE.to_string();
    };
    if existing.starts_with(BRIDGE_UPGRADE_NOTICE) {
        return existing.to_string();
    }
    format!("{BRIDGE_UPGRADE_NOTICE}\n\n{existing}")
}

/// Resolves the effective update target, redirecting `< 0.20.9` clients seeing `>= 1.0.0`
/// to the `v0.20.9` bridge release (or suppressing the update if the bridge release is unavailable).
pub fn resolve_release_with_bridge(
    current_version: &str,
    latest_release: &GithubLatestRelease,
    bridge_release: Option<&GithubLatestRelease>,
) -> Option<ReleaseUpdateInfo> {
    let latest_tag = latest_release.tag_name.as_deref()?.trim();
    match evaluate_bridge_policy(current_version, latest_tag)? {
        UpdateBridgeDecision::AllowDirect => parse_latest_release(current_version, latest_release),
        UpdateBridgeDecision::RequireBridge { .. } => {
            let bridge = bridge_release?;
            parse_latest_release(current_version, bridge)
        }
    }
}

/// Pure semver comparator & parser (ignores drafts/prereleases and non-newer versions).
pub fn parse_latest_release(
    current_version: &str,
    release: &GithubLatestRelease,
) -> Option<ReleaseUpdateInfo> {
    if release.draft || release.prerelease {
        return None;
    }

    let tag_name = release.tag_name.as_deref()?.trim();
    if tag_name.is_empty() {
        return None;
    }

    let current = parse_semver_triplet(current_version)?;
    let latest = parse_semver_triplet(tag_name)?;
    if latest <= current {
        return None;
    }

    let version = format!("{}.{}.{}", latest.0, latest.1, latest.2);
    let html_url = release
        .html_url
        .as_deref()
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| {
            format!("https://github.com/{ORBIT_GITHUB_REPO}/releases/tag/{tag_name}")
        });
    let title = release
        .name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(ToOwned::to_owned);

    Some(ReleaseUpdateInfo {
        version,
        tag_name: tag_name.to_string(),
        html_url,
        title,
    })
}

async fn fetch_release_by_url(
    client: &reqwest::Client,
    url: &str,
) -> Option<GithubLatestRelease> {
    let response = match client
        .get(url)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
    {
        Ok(resp) => resp,
        Err(err) => {
            tracing::debug!(error = %err, url = %url, "GitHub release update check failed");
            return None;
        }
    };

    let status = response.status();
    if status == reqwest::StatusCode::FORBIDDEN || status == reqwest::StatusCode::TOO_MANY_REQUESTS
    {
        tracing::debug!(status = %status, url = %url, "GitHub release update check rate-limited");
        return None;
    }
    if !status.is_success() {
        tracing::debug!(status = %status, url = %url, "GitHub release update check returned non-success status");
        return None;
    }

    match response.json::<GithubLatestRelease>().await {
        Ok(release) => Some(release),
        Err(err) => {
            tracing::debug!(error = %err, url = %url, "Failed to parse GitHub release payload");
            None
        }
    }
}

/// Non-blocking async check against GitHub Releases API (5s timeout, User-Agent: orbit-desktop).
/// Returns Ok(None) gracefully on network errors, non-2xx, or HTTP 403/429 rate limits.
pub async fn check_latest_release(
    current_version: &str,
) -> Result<Option<ReleaseUpdateInfo>, String> {
    let client = match reqwest::Client::builder()
        .timeout(Duration::from_secs(RELEASE_CHECK_TIMEOUT_SECS))
        .user_agent(USER_AGENT)
        .build()
    {
        Ok(client) => client,
        Err(err) => {
            tracing::debug!(error = %err, "Failed to build HTTP client for release update check");
            return Ok(None);
        }
    };

    let latest_url = format!("https://api.github.com/repos/{ORBIT_GITHUB_REPO}/releases/latest");
    let Some(latest) = fetch_release_by_url(&client, &latest_url).await else {
        return Ok(None);
    };

    let decision = latest
        .tag_name
        .as_deref()
        .and_then(|tag| evaluate_bridge_policy(current_version, tag));

    if let Some(UpdateBridgeDecision::RequireBridge { bridge_tag }) = decision {
        let bridge_url =
            format!("https://api.github.com/repos/{ORBIT_GITHUB_REPO}/releases/tags/{bridge_tag}");
        let bridge = fetch_release_by_url(&client, &bridge_url).await;
        return Ok(resolve_release_with_bridge(
            current_version,
            &latest,
            bridge.as_ref(),
        ));
    }

    Ok(parse_latest_release(current_version, &latest))
}

#[cfg(test)]
#[path = "tests/releases.rs"]
mod tests;
