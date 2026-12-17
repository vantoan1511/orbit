use std::io::{BufReader, Read};
use std::path::Path;

use sha2::{Digest, Sha256};

use super::types::UpdaterError;

const SHA256_HEX_LEN: usize = 64;

fn normalize_sha256_hex(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.len() != SHA256_HEX_LEN || !trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(trimmed.to_ascii_lowercase())
}

fn parse_manifest_line(line: &str) -> Option<(&str, &str, &str)> {
    let (hash_part, rest) = line.split_once(char::is_whitespace)?;
    let filename = rest.trim().trim_start_matches('*');
    if filename.is_empty() {
        return None;
    }
    let basename = filename.rsplit(['/', '\\']).next().unwrap_or(filename);
    if basename.is_empty() {
        return None;
    }
    Some((hash_part, filename, basename))
}

/// Parses all valid `(asset_basename, lowercase_sha256)` pairs from a `SHA256SUMS.txt`
/// manifest, ignoring blank lines, comments (`#`), and malformed lines.
pub fn parse_sha256_manifest_entries(content: &str) -> Vec<(String, String)> {
    content
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(|line| {
            let (hash_part, _, basename) = parse_manifest_line(line)?;
            let digest = normalize_sha256_hex(hash_part)?;
            Some((basename.to_string(), digest))
        })
        .collect()
}

/// Parses the expected SHA-256 digest for `asset_name` from either a `SHA256SUMS.txt`
/// manifest (`<64-hex>  <filename>` or `<64-hex> *<filename>`) or a single-file
/// `<asset>.sha256` containing a bare 64-char hex digest.
pub fn parse_sha256_for_asset(content: &str, asset_name: &str) -> Result<String, UpdaterError> {
    let lines: Vec<&str> = content
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect();

    if lines.is_empty() {
        return Err(UpdaterError::InvalidChecksum(
            "Checksum file is empty".to_string(),
        ));
    }

    if lines.len() == 1 && !lines[0].contains(char::is_whitespace) {
        return normalize_sha256_hex(lines[0]).ok_or_else(|| {
            UpdaterError::InvalidChecksum(format!("Malformed SHA-256 digest: '{}'", lines[0]))
        });
    }

    for line in &lines {
        let Some((hash_part, filename, basename)) = parse_manifest_line(line) else {
            continue;
        };

        if filename == asset_name || basename == asset_name {
            return normalize_sha256_hex(hash_part).ok_or_else(|| {
                UpdaterError::InvalidChecksum(format!(
                    "Malformed SHA-256 digest for '{asset_name}': '{hash_part}'"
                ))
            });
        }
    }

    Err(UpdaterError::InvalidChecksum(format!(
        "No SHA-256 entry found for asset '{asset_name}'"
    )))
}

/// Computes the lowercase hex SHA-256 digest of a file using streaming buffered reads.
pub fn compute_file_sha256(path: &Path) -> Result<String, UpdaterError> {
    let file = std::fs::File::open(path)
        .map_err(|err| UpdaterError::Io(format!("Failed to open '{}': {err}", path.display())))?;
    let mut reader = BufReader::new(file);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 16 * 1024];

    loop {
        let n = reader.read(&mut buf).map_err(|err| {
            UpdaterError::Io(format!("Failed to read '{}': {err}", path.display()))
        })?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }

    let digest = hasher.finalize();
    let mut hex = String::with_capacity(SHA256_HEX_LEN);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    Ok(hex)
}
