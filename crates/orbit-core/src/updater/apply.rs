use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::config::OrbitConfig;

use super::launcher::InstallerLauncher;
use super::types::{ApplyOutcome, StagedUpdate, UpdateArtifactKind, UpdaterError};

fn append_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut os: OsString = path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

fn move_or_copy_file(src: &Path, dst: &Path) -> std::io::Result<()> {
    match std::fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(_) => {
            std::fs::copy(src, dst)?;
            let _ = std::fs::remove_file(src);
            Ok(())
        }
    }
}

fn restore_previous_binary(old_path: &Path, backup_path: &Path, target_exe: &Path) -> bool {
    let _ = std::fs::remove_file(target_exe);
    if old_path.exists() && std::fs::rename(old_path, target_exe).is_ok() {
        return true;
    }
    if backup_path.exists() && std::fs::copy(backup_path, target_exe).is_ok() {
        return true;
    }
    false
}

/// Replaces `target_exe` with `staged_path` transactionally.
/// Creates `<target_exe>.bak`, renames `target_exe` → `<target_exe>.old`, moves `staged_path` → `target_exe`,
/// and verifies the replacement is non-empty. Any failure after rename restores the previous binary.
pub fn apply_binary_update(
    staged_path: &Path,
    target_exe: &Path,
) -> Result<ApplyOutcome, UpdaterError> {
    let staged_meta = std::fs::metadata(staged_path).map_err(|err| {
        UpdaterError::InvalidStagedArtifact(format!(
            "Staged artifact '{}' is unreadable: {err}",
            staged_path.display()
        ))
    })?;
    if !staged_meta.is_file() || staged_meta.len() == 0 {
        return Err(UpdaterError::InvalidStagedArtifact(format!(
            "Staged artifact '{}' must be a non-empty file",
            staged_path.display()
        )));
    }

    if !target_exe.exists() {
        return Err(UpdaterError::ApplyFailed {
            detail: format!("Target executable '{}' does not exist", target_exe.display()),
            rolled_back: false,
        });
    }

    let backup_path = append_suffix(target_exe, ".bak");
    let old_path = append_suffix(target_exe, ".old");

    let _ = std::fs::remove_file(&backup_path);
    let _ = std::fs::remove_file(&old_path);

    std::fs::copy(target_exe, &backup_path).map_err(|err| UpdaterError::ApplyFailed {
        detail: format!("Failed to create backup '{}': {err}", backup_path.display()),
        rolled_back: false,
    })?;

    std::fs::rename(target_exe, &old_path).map_err(|err| UpdaterError::ApplyFailed {
        detail: format!(
            "Failed to move running binary to '{}': {err}",
            old_path.display()
        ),
        rolled_back: false,
    })?;

    if let Err(err) = move_or_copy_file(staged_path, target_exe) {
        let rolled_back = restore_previous_binary(&old_path, &backup_path, target_exe);
        return Err(UpdaterError::ApplyFailed {
            detail: format!("Failed to place staged binary: {err}"),
            rolled_back,
        });
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(err) =
            std::fs::set_permissions(target_exe, std::fs::Permissions::from_mode(0o755))
        {
            let rolled_back = restore_previous_binary(&old_path, &backup_path, target_exe);
            return Err(UpdaterError::ApplyFailed {
                detail: format!("Failed to set executable permissions: {err}"),
                rolled_back,
            });
        }
    }

    let replaced_ok = std::fs::metadata(target_exe)
        .map(|m| m.is_file() && m.len() > 0)
        .unwrap_or(false);
    if !replaced_ok {
        let rolled_back = restore_previous_binary(&old_path, &backup_path, target_exe);
        return Err(UpdaterError::ApplyFailed {
            detail: "Replaced binary is missing or empty after move".to_string(),
            rolled_back,
        });
    }

    Ok(ApplyOutcome::BinaryReplaced {
        target_exe: target_exe.to_path_buf(),
        backup_path,
    })
}

/// Applies a verified `StagedUpdate` by either transactionally replacing `target_exe`
/// (`UpdateArtifactKind::Binary`) or launching the installer via `launcher` (`UpdateArtifactKind::Installer`).
pub fn apply_update(
    staged: &StagedUpdate,
    target_exe: &Path,
    launcher: &dyn InstallerLauncher,
) -> Result<ApplyOutcome, UpdaterError> {
    match staged.artifact_kind {
        UpdateArtifactKind::Binary => apply_binary_update(&staged.staged_path, target_exe),
        UpdateArtifactKind::Installer => {
            launcher.launch(&staged.staged_path)?;
            Ok(ApplyOutcome::InstallerLaunched {
                installer_path: staged.staged_path.clone(),
            })
        }
    }
}

/// `<orbit config dir>/updates` — staging directory for downloaded update artifacts.
pub fn default_staging_dir() -> Result<PathBuf, UpdaterError> {
    OrbitConfig::config_dir()
        .map(|dir| dir.join("updates"))
        .ok_or_else(|| UpdaterError::Io("Orbit config directory is unavailable".to_string()))
}

/// Spawns `exe` with null stdio and no arguments so Orbit can relaunch after a binary swap.
pub fn relaunch(exe: &Path) -> Result<(), UpdaterError> {
    std::process::Command::new(exe)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(drop)
        .map_err(|err| UpdaterError::Io(format!("Failed to relaunch '{}': {err}", exe.display())))
}

/// Best-effort cleanup of `<target_exe>.old` and `<target_exe>.bak` left behind after
/// a previous self-binary update.
pub fn cleanup_stale_update_artifacts(target_exe: &Path) {
    let old_path = append_suffix(target_exe, ".old");
    let backup_path = append_suffix(target_exe, ".bak");
    let _ = std::fs::remove_file(old_path);
    let _ = std::fs::remove_file(backup_path);
}
