use std::io::Read;

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use flate2::read::GzDecoder;
use serde::Deserialize;
use serde_json::Value;

use crate::helm::HelmError;

/// Cap decompressed Helm release payloads to guard against zip bombs.
pub const MAX_RELEASE_DECOMPRESSED_BYTES: usize = 32 * 1024 * 1024;
const GZIP_MAGIC: [u8; 2] = [0x1f, 0x8b];
const HELM_RELEASE_NAME_PREFIX: &str = "sh.helm.release.v1.";

#[derive(Debug, Clone, Default, Deserialize)]
pub struct RawHelmRelease {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub namespace: String,
    #[serde(default)]
    pub version: i64,
    #[serde(default)]
    pub info: RawHelmReleaseInfo,
    #[serde(default)]
    pub chart: RawHelmChart,
    #[serde(default)]
    pub config: Value,
    #[serde(default)]
    pub manifest: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct RawHelmReleaseInfo {
    #[serde(default)]
    pub first_deployed: Option<String>,
    #[serde(default)]
    pub last_deployed: Option<String>,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub notes: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct RawHelmChart {
    #[serde(default)]
    pub metadata: RawHelmChartMetadata,
    #[serde(default)]
    pub values: Value,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct RawHelmChartMetadata {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default, rename = "appVersion")]
    pub app_version: String,
}

/// Decodes a Helm v3 `data.release` payload.
///
/// Helm v3 stores release objects as `base64(gzip(json))` (or uncompressed `base64(json)`
/// in older/custom drivers). Secret data in Kubernetes is already base64-decoded once by
/// `k8s-openapi`'s `ByteString`, so `raw_bytes` contains the inner base64 ASCII bytes.
pub fn decode_release_payload(raw_bytes: &[u8]) -> Result<RawHelmRelease, HelmError> {
    let trimmed = trim_ascii_whitespace(raw_bytes);
    if trimmed.is_empty() {
        return Err(HelmError::Decode("Helm release payload is empty".to_string()));
    }

    let decoded = BASE64_STANDARD
        .decode(trimmed)
        .map_err(|err| HelmError::Decode(format!("Failed to base64-decode Helm release: {err}")))?;

    let json_bytes = if decoded.starts_with(&GZIP_MAGIC) {
        decompress_gzip_bounded(&decoded, MAX_RELEASE_DECOMPRESSED_BYTES)?
    } else {
        decoded
    };

    serde_json::from_slice(&json_bytes)
        .map_err(|err| HelmError::Decode(format!("Failed to parse Helm release JSON: {err}")))
}

/// Parses `sh.helm.release.v1.<release-name>.v<revision>` into `(release_name, revision)`.
pub fn parse_release_name_and_revision(object_name: &str) -> Option<(String, i64)> {
    let rest = object_name.strip_prefix(HELM_RELEASE_NAME_PREFIX)?;
    let (name, rev_str) = rest.rsplit_once(".v")?;
    if name.is_empty() {
        return None;
    }
    let revision = rev_str.parse::<i64>().ok()?;
    if revision <= 0 {
        return None;
    }
    Some((name.to_string(), revision))
}

fn trim_ascii_whitespace(bytes: &[u8]) -> &[u8] {
    let start = bytes
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|b| !b.is_ascii_whitespace())
        .map_or(start, |idx| idx + 1);
    &bytes[start..end]
}

pub(crate) fn decompress_gzip_bounded(compressed: &[u8], max_bytes: usize) -> Result<Vec<u8>, HelmError> {
    let decoder = GzDecoder::new(compressed);
    let mut limited = decoder.take((max_bytes as u64).saturating_add(1));
    let mut output = Vec::new();
    limited
        .read_to_end(&mut output)
        .map_err(|err| HelmError::Decode(format!("Failed to gunzip Helm release: {err}")))?;
    if output.len() > max_bytes {
        return Err(HelmError::Decode(format!(
            "Helm release payload exceeds maximum decompressed size ({max_bytes} bytes)"
        )));
    }
    Ok(output)
}
