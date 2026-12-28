use std::ffi::OsString;
use std::path::Path;

use super::types::InstallerLaunchError;

pub trait InstallerLauncher: Send + Sync {
    fn launch(&self, installer: &Path) -> Result<(), InstallerLaunchError>;
}

pub struct ShellInstallerLauncher;

/// Resolves the macOS command and arguments used to open a downloaded update artifact.
/// Bundle/image extensions (`.dmg`, `.pkg`, `.app`) are opened via `/usr/bin/open`;
/// raw binaries are executed directly.
pub fn macos_launch_spec(installer: &Path) -> (OsString, Vec<OsString>) {
    let is_bundle_or_image = installer
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ext.eq_ignore_ascii_case("dmg")
                || ext.eq_ignore_ascii_case("pkg")
                || ext.eq_ignore_ascii_case("app")
        });

    if is_bundle_or_image {
        (
            OsString::from("/usr/bin/open"),
            vec![installer.as_os_str().to_os_string()],
        )
    } else {
        (installer.as_os_str().to_os_string(), Vec::new())
    }
}

#[cfg(windows)]
impl InstallerLauncher for ShellInstallerLauncher {
    fn launch(&self, installer: &Path) -> Result<(), InstallerLaunchError> {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Foundation::GetLastError;
        use windows_sys::Win32::UI::Shell::{
            SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let verb_wide: Vec<u16> = std::ffi::OsStr::new("open")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let file_wide: Vec<u16> = installer
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        // SAFETY: `info` is stack-allocated and zero-initialized with `cbSize` set to
        // `size_of::<SHELLEXECUTEINFOW>()`. `verb_wide` and `file_wide` are null-terminated
        // UTF-16 buffers that outlive the synchronous `ShellExecuteExW` call (SEE_MASK_NOASYNC).
        let success = unsafe {
            let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
            info.fMask = SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI;
            info.lpVerb = verb_wide.as_ptr();
            info.lpFile = file_wide.as_ptr();
            info.nShow = SW_SHOWNORMAL;
            ShellExecuteExW(&mut info)
        };

        if success == 0 {
            let os_code = unsafe { GetLastError() };
            Err(classify_launch_error(os_code))
        } else {
            Ok(())
        }
    }
}

#[cfg(target_os = "macos")]
impl InstallerLauncher for ShellInstallerLauncher {
    fn launch(&self, installer: &Path) -> Result<(), InstallerLaunchError> {
        let (program, args) = macos_launch_spec(installer);
        let mut cmd = std::process::Command::new(&program);
        cmd.args(args);

        if program == "/usr/bin/open" {
            match cmd.status() {
                Ok(status) if status.success() => Ok(()),
                Ok(status) => Err(InstallerLaunchError::Failed {
                    os_code: status.code().map(|c| c as u32),
                    detail: format!("/usr/bin/open exited with status {status}"),
                }),
                Err(e) => Err(InstallerLaunchError::Failed {
                    os_code: e.raw_os_error().map(|c| c as u32),
                    detail: e.to_string(),
                }),
            }
        } else {
            match cmd.spawn() {
                Ok(_) => Ok(()),
                Err(e) => Err(InstallerLaunchError::Failed {
                    os_code: e.raw_os_error().map(|c| c as u32),
                    detail: e.to_string(),
                }),
            }
        }
    }
}

#[cfg(all(not(windows), not(target_os = "macos")))]
impl InstallerLauncher for ShellInstallerLauncher {
    fn launch(&self, installer: &Path) -> Result<(), InstallerLaunchError> {
        match std::process::Command::new(installer).spawn() {
            Ok(_) => Ok(()),
            Err(e) => Err(InstallerLaunchError::Failed {
                os_code: e.raw_os_error().map(|c| c as u32),
                detail: e.to_string(),
            }),
        }
    }
}

pub const ERROR_ACCESS_DENIED: u32 = 5;
pub const ERROR_CANCELLED: u32 = 1223;
pub const UNKNOWN_SHELL_FAILURE_DETAIL: &str = "Unknown Windows Shell execution failure";

pub const ELEVATION_DENIED_CODES: [u32; 2] = [ERROR_CANCELLED, ERROR_ACCESS_DENIED];

pub fn classify_launch_error(os_code: u32) -> InstallerLaunchError {
    if ELEVATION_DENIED_CODES.contains(&os_code) {
        InstallerLaunchError::ElevationDenied
    } else {
        let detail = if os_code == 0 {
            UNKNOWN_SHELL_FAILURE_DETAIL.to_string()
        } else {
            std::io::Error::from_raw_os_error(os_code as i32).to_string()
        };
        InstallerLaunchError::Failed {
            os_code: Some(os_code),
            detail,
        }
    }
}
