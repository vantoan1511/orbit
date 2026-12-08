use std::time::Duration;

use serde::{Deserialize, Serialize};

pub const ORBIT_GITHUB_REPO: &str = "vantoan1511/orbit";
const RELEASE_CHECK_TIMEOUT_SECS: u64 = 5;
const USER_AGENT: &str = "orbit-desktop";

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

    let url = format!("https://api.github.com/repos/{ORBIT_GITHUB_REPO}/releases/latest");
    let response = match client
        .get(&url)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
    {
        Ok(resp) => resp,
        Err(err) => {
            tracing::debug!(error = %err, "GitHub release update check failed");
            return Ok(None);
        }
    };

    let status = response.status();
    if status == reqwest::StatusCode::FORBIDDEN || status == reqwest::StatusCode::TOO_MANY_REQUESTS
    {
        tracing::debug!(status = %status, "GitHub release update check rate-limited");
        return Ok(None);
    }
    if !status.is_success() {
        tracing::debug!(status = %status, "GitHub release update check returned non-success status");
        return Ok(None);
    }

    let release = match response.json::<GithubLatestRelease>().await {
        Ok(release) => release,
        Err(err) => {
            tracing::debug!(error = %err, "Failed to parse GitHub latest release payload");
            return Ok(None);
        }
    };

    Ok(parse_latest_release(current_version, &release))
}

#[cfg(test)]
#[path = "tests/releases.rs"]
mod tests;
