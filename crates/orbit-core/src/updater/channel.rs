pub const MICROSOFT_STORE_UPDATES_URI: &str = "ms-windows-store://downloadsandupdates";
pub const INSTALL_CHANNEL_ENV_VAR: &str = "ORBIT_INSTALL_CHANNEL";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InstallChannel {
    #[default]
    Standalone,
    MicrosoftStore,
}

impl InstallChannel {
    pub const fn is_store_managed(self) -> bool {
        matches!(self, Self::MicrosoftStore)
    }
}

/// Pure resolver for deterministic cross-platform unit testing.
/// Env override (`ms-store`, `microsoft-store`, `store`, `standalone`, case-insensitive)
/// takes precedence over the OS package-identity probe.
pub fn resolve_install_channel(
    env_override: Option<&str>,
    has_package_identity: bool,
) -> InstallChannel {
    if let Some(raw) = env_override {
        match raw.trim().to_ascii_lowercase().as_str() {
            "ms-store" | "microsoft-store" | "store" => return InstallChannel::MicrosoftStore,
            "standalone" => return InstallChannel::Standalone,
            _ => {}
        }
    }

    if has_package_identity {
        InstallChannel::MicrosoftStore
    } else {
        InstallChannel::Standalone
    }
}

/// Detects the active install channel for the current process.
/// On Windows, probes `GetCurrentPackageFullName` (`ERROR_INSUFFICIENT_BUFFER` or
/// `ERROR_SUCCESS` indicates MSIX/Store package identity).
pub fn detect_install_channel() -> InstallChannel {
    let env_override = std::env::var(INSTALL_CHANNEL_ENV_VAR).ok();
    resolve_install_channel(env_override.as_deref(), has_msix_package_identity())
}

#[cfg(windows)]
fn has_msix_package_identity() -> bool {
    use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS};
    use windows_sys::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;

    let mut length: u32 = 0;
    // SAFETY: Passing a valid mutable `length` initialized to 0 and a null buffer
    // queries the required buffer size without writing any memory.
    let status = unsafe { GetCurrentPackageFullName(&mut length, std::ptr::null_mut()) };
    status == ERROR_INSUFFICIENT_BUFFER || status == ERROR_SUCCESS
}

#[cfg(not(windows))]
fn has_msix_package_identity() -> bool {
    false
}

/// Returns the compile-time `ORBIT_MS_STORE_PRODUCT_ID` if set and non-empty.
pub fn configured_store_product_id() -> Option<&'static str> {
    option_env!("ORBIT_MS_STORE_PRODUCT_ID")
        .map(str::trim)
        .filter(|id| !id.is_empty())
}

/// Builds the Microsoft Store protocol URI (`ms-windows-store://pdp/?productid=<ID>`
/// for valid alphanumeric IDs, otherwise `ms-windows-store://downloadsandupdates`).
pub fn microsoft_store_uri(product_id: Option<&str>) -> String {
    match product_id
        .map(str::trim)
        .filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric()))
    {
        Some(id) => format!("ms-windows-store://pdp/?productid={id}"),
        None => MICROSOFT_STORE_UPDATES_URI.to_string(),
    }
}
