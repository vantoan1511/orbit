use std::path::{Path, PathBuf};

use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc;

use super::checksum::{compute_file_sha256, parse_sha256_for_asset};
use super::discovery::USER_AGENT;
use super::types::{
    DownloadProgress, StagedUpdate, UpdateCandidate, UpdaterError, VerificationMode,
    is_trusted_update_url,
};

/// Resolves atomic `.part` and final staging paths inside `staging_dir`.
/// Sanitizes `asset_name` to its basename to prevent path traversal.
pub fn resolve_staging_paths(staging_dir: &Path, asset_name: &str) -> (PathBuf, PathBuf) {
    let sanitized = Path::new(asset_name)
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty() && *name != "." && *name != "..")
        .unwrap_or("orbit_update.bin");

    let part_path = staging_dir.join(format!("{sanitized}.part"));
    let final_path = staging_dir.join(sanitized);
    (part_path, final_path)
}

/// Downloads `candidate` to `<staging_dir>/<asset>.part`, verifies `Content-Length`
/// and optional SHA-256 digest, and atomically promotes `.part` to the final path.
pub async fn download_and_verify(
    candidate: &UpdateCandidate,
    staging_dir: &Path,
    progress_tx: Option<mpsc::Sender<DownloadProgress>>,
) -> Result<StagedUpdate, UpdaterError> {
    if !is_trusted_update_url(&candidate.download_url) {
        return Err(UpdaterError::UntrustedUrl(candidate.download_url.clone()));
    }
    if let Some(checksum_url) = &candidate.checksum_url
        && !is_trusted_update_url(checksum_url)
    {
        return Err(UpdaterError::UntrustedUrl(checksum_url.clone()));
    }

    download_and_verify_unchecked_origin(candidate, staging_dir, progress_tx).await
}

pub(crate) async fn download_and_verify_unchecked_origin(
    candidate: &UpdateCandidate,
    staging_dir: &Path,
    progress_tx: Option<mpsc::Sender<DownloadProgress>>,
) -> Result<StagedUpdate, UpdaterError> {
    let (part_path, final_path) = resolve_staging_paths(staging_dir, &candidate.asset_name);
    tokio::fs::create_dir_all(staging_dir)
        .await
        .map_err(|err| UpdaterError::Io(format!("Failed to create staging dir: {err}")))?;

    let result =
        stage_and_verify_part(candidate, &part_path, &final_path, progress_tx).await;
    if result.is_err() {
        let _ = tokio::fs::remove_file(&part_path).await;
    }
    result
}

async fn stage_and_verify_part(
    candidate: &UpdateCandidate,
    part_path: &Path,
    final_path: &Path,
    progress_tx: Option<mpsc::Sender<DownloadProgress>>,
) -> Result<StagedUpdate, UpdaterError> {
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .build()
        .map_err(|err| UpdaterError::Http(err.to_string()))?;

    let (downloaded, expected_total) =
        stream_to_part_file(&client, candidate, part_path, progress_tx).await?;

    if let Some(expected) = expected_total
        && downloaded != expected
    {
        return Err(UpdaterError::SizeMismatch {
            expected,
            actual: downloaded,
        });
    }

    let part_for_hash = part_path.to_path_buf();
    let actual_sha256 = tokio::task::spawn_blocking(move || compute_file_sha256(&part_for_hash))
        .await
        .map_err(|err| UpdaterError::Io(format!("SHA-256 task join error: {err}")))??;

    let verification_mode = verify_checksum_if_present(
        &client,
        candidate.checksum_url.as_deref(),
        &candidate.asset_name,
        &actual_sha256,
    )
    .await?;

    tokio::fs::rename(part_path, final_path)
        .await
        .map_err(|err| UpdaterError::Io(format!("Failed to promote staged update: {err}")))?;

    Ok(StagedUpdate {
        version: candidate.version.clone(),
        asset_name: candidate.asset_name.clone(),
        artifact_kind: candidate.artifact_kind,
        staged_path: final_path.to_path_buf(),
        sha256: actual_sha256,
        verification_mode,
    })
}

async fn stream_to_part_file(
    client: &reqwest::Client,
    candidate: &UpdateCandidate,
    part_path: &Path,
    progress_tx: Option<mpsc::Sender<DownloadProgress>>,
) -> Result<(u64, Option<u64>), UpdaterError> {
    let mut response = client
        .get(&candidate.download_url)
        .send()
        .await
        .map_err(|err| UpdaterError::Http(err.to_string()))?;

    if !response.status().is_success() {
        return Err(UpdaterError::Http(format!(
            "Download returned HTTP {}",
            response.status()
        )));
    }

    let expected_total = response.content_length().or(candidate.expected_size);
    let mut file = tokio::fs::File::create(part_path)
        .await
        .map_err(|err| UpdaterError::Io(format!("Failed to create .part file: {err}")))?;

    let mut downloaded: u64 = 0;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|err| UpdaterError::Http(format!("Download stream error: {err}")))?
    {
        file.write_all(&chunk)
            .await
            .map_err(|err| UpdaterError::Io(format!("Failed writing .part file: {err}")))?;
        downloaded += chunk.len() as u64;

        if let Some(tx) = &progress_tx {
            let percentage = expected_total
                .filter(|&total| total > 0)
                .map(|total| ((downloaded as f64 / total as f64) * 100.0).min(100.0) as u8);
            let _ = tx
                .send(DownloadProgress {
                    downloaded_bytes: downloaded,
                    total_bytes: expected_total,
                    percentage,
                })
                .await;
        }
    }

    file.flush()
        .await
        .map_err(|err| UpdaterError::Io(format!("Failed flushing .part file: {err}")))?;

    Ok((downloaded, expected_total))
}

async fn verify_checksum_if_present(
    client: &reqwest::Client,
    checksum_url: Option<&str>,
    asset_name: &str,
    actual_sha256: &str,
) -> Result<VerificationMode, UpdaterError> {
    let Some(url) = checksum_url else {
        return Ok(VerificationMode::TrustedHttpsContentLength);
    };

    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|err| UpdaterError::Http(format!("Failed to fetch checksum: {err}")))?;
    if !resp.status().is_success() {
        return Err(UpdaterError::Http(format!(
            "Checksum fetch returned HTTP {}",
            resp.status()
        )));
    }

    let body = resp
        .text()
        .await
        .map_err(|err| UpdaterError::Http(format!("Failed to read checksum body: {err}")))?;
    let expected_sha256 = parse_sha256_for_asset(&body, asset_name)?;

    if actual_sha256 != expected_sha256 {
        return Err(UpdaterError::ChecksumMismatch {
            expected: expected_sha256,
            actual: actual_sha256.to_string(),
        });
    }

    Ok(VerificationMode::Sha256)
}
