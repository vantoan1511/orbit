pub mod apply;
pub mod channel;
pub mod checksum;
pub mod discovery;
pub mod download;
pub mod launcher;
pub mod types;

pub use apply::{
    apply_binary_update, apply_update, cleanup_stale_update_artifacts, default_staging_dir,
    relaunch,
};
pub use channel::{
    INSTALL_CHANNEL_ENV_VAR, InstallChannel, MICROSOFT_STORE_UPDATES_URI,
    configured_store_product_id, detect_install_channel, microsoft_store_uri,
    resolve_install_channel,
};
pub use checksum::{compute_file_sha256, parse_sha256_for_asset, parse_sha256_manifest_entries};
pub use discovery::{
    aggregate_release_notes, check_for_update, check_for_update_with_base_url,
    check_for_update_with_endpoints, evaluate_github_release, fetch_release_notes_for_version,
    fetch_release_notes_for_version_with_base_url, find_checksum_asset,
    parse_release_tag_from_location, select_platform_asset,
};
pub use download::{download_and_verify, resolve_staging_paths};
pub use launcher::{
    ELEVATION_DENIED_CODES, ERROR_ACCESS_DENIED, ERROR_CANCELLED, InstallerLauncher,
    ShellInstallerLauncher, UNKNOWN_SHELL_FAILURE_DETAIL, classify_launch_error,
    macos_launch_spec,
};
pub use types::{
    ApplyOutcome, DownloadProgress, GithubReleaseAsset, GithubReleaseItem, InstallerLaunchError,
    Platform, StagedUpdate, TRUSTED_DOWNLOAD_PREFIX, UpdateArtifactKind, UpdateCandidate,
    UpdaterError, VerificationMode, extract_release_tag_from_url, is_trusted_update_url,
    validate_update_request, validate_update_target,
};

#[cfg(test)]
#[path = "../tests/updater.rs"]
mod tests;
