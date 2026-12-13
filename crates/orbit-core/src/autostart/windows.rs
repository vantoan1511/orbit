#[cfg(windows)]
use super::backend::{
    AutostartBackend, AutostartBackendKind, AutostartEntry, AutostartError, RegisteredEntry,
};
#[cfg(windows)]
use super::format_windows_run_value;

#[cfg(windows)]
const DEFAULT_RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

#[cfg(windows)]
fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Windows `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` autostart backend.
#[cfg(windows)]
#[derive(Debug, Clone)]
pub struct WindowsRunKeyBackend {
    subkey: String,
}

#[cfg(windows)]
impl WindowsRunKeyBackend {
    pub fn current_user_run() -> Self {
        Self {
            subkey: DEFAULT_RUN_SUBKEY.to_string(),
        }
    }

    pub fn sandbox(subkey: String) -> Self {
        Self { subkey }
    }
}

#[cfg(windows)]
impl AutostartBackend for WindowsRunKeyBackend {
    fn kind(&self) -> AutostartBackendKind {
        AutostartBackendKind::WindowsRegistry
    }

    fn target_description(&self) -> String {
        format!(r"HKCU\{}", self.subkey)
    }

    fn register(&self, entry: &AutostartEntry) -> Result<(), AutostartError> {
        use windows_sys::Win32::Foundation::ERROR_SUCCESS;
        use windows_sys::Win32::System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
            RegCloseKey, RegCreateKeyExW, RegSetValueExW,
        };

        let subkey_w = to_wide_null(&self.subkey);
        let name_w = to_wide_null(&entry.name);
        let value = format_windows_run_value(&entry.executable, &entry.args);
        let value_w = to_wide_null(&value);
        let value_bytes = value_w.len() * std::mem::size_of::<u16>();

        let mut hkey: HKEY = std::ptr::null_mut();
        // SAFETY: Passing valid null-terminated UTF-16 subkey and output HKEY pointer to Win32 RegCreateKeyExW.
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                subkey_w.as_ptr(),
                0,
                std::ptr::null_mut(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                std::ptr::null(),
                &mut hkey,
                std::ptr::null_mut(),
            )
        };
        if status != ERROR_SUCCESS {
            return Err(AutostartError::Registry(format!(
                "RegCreateKeyExW failed for HKCU\\{} (code {status})",
                self.subkey
            )));
        }

        // SAFETY: hkey is valid; name_w and value_w are null-terminated UTF-16 buffers with exact byte length.
        let set_status = unsafe {
            RegSetValueExW(
                hkey,
                name_w.as_ptr(),
                0,
                REG_SZ,
                value_w.as_ptr().cast::<u8>(),
                value_bytes as u32,
            )
        };
        // SAFETY: hkey was opened above and must be closed once.
        unsafe {
            RegCloseKey(hkey);
        }

        if set_status != ERROR_SUCCESS {
            return Err(AutostartError::Registry(format!(
                "RegSetValueExW failed for '{}' (code {set_status})",
                entry.name
            )));
        }
        Ok(())
    }

    fn unregister(&self, name: &str) -> Result<(), AutostartError> {
        use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
        use windows_sys::Win32::System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, RegCloseKey, RegDeleteValueW, RegOpenKeyExW,
        };

        let subkey_w = to_wide_null(&self.subkey);
        let name_w = to_wide_null(name);
        let mut hkey: HKEY = std::ptr::null_mut();

        // SAFETY: Passing valid null-terminated UTF-16 subkey to Win32 RegOpenKeyExW.
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                subkey_w.as_ptr(),
                0,
                KEY_SET_VALUE,
                &mut hkey,
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        if status != ERROR_SUCCESS {
            return Err(AutostartError::Registry(format!(
                "RegOpenKeyExW failed for HKCU\\{} (code {status})",
                self.subkey
            )));
        }

        // SAFETY: hkey is valid and name_w is null-terminated UTF-16.
        let del_status = unsafe { RegDeleteValueW(hkey, name_w.as_ptr()) };
        // SAFETY: hkey was opened above and must be closed once.
        unsafe {
            RegCloseKey(hkey);
        }

        if del_status != ERROR_SUCCESS && del_status != ERROR_FILE_NOT_FOUND {
            return Err(AutostartError::Registry(format!(
                "RegDeleteValueW failed for '{name}' (code {del_status})"
            )));
        }
        Ok(())
    }

    fn list(&self) -> Result<Vec<RegisteredEntry>, AutostartError> {
        use windows_sys::Win32::Foundation::{
            ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS,
        };
        use windows_sys::Win32::System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, REG_EXPAND_SZ, REG_SZ, RegCloseKey,
            RegEnumValueW, RegOpenKeyExW,
        };

        let subkey_w = to_wide_null(&self.subkey);
        let mut hkey: HKEY = std::ptr::null_mut();

        // SAFETY: Passing valid null-terminated UTF-16 subkey to Win32 RegOpenKeyExW.
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                subkey_w.as_ptr(),
                0,
                KEY_QUERY_VALUE,
                &mut hkey,
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(Vec::new());
        }
        if status != ERROR_SUCCESS {
            return Err(AutostartError::Registry(format!(
                "RegOpenKeyExW failed for HKCU\\{} (code {status})",
                self.subkey
            )));
        }

        let mut results = Vec::new();
        let mut index: u32 = 0;

        loop {
            let mut name_buf = vec![0u16; 512];
            let mut name_len = name_buf.len() as u32;
            let mut value_type: u32 = 0;
            let mut data_buf = vec![0u8; 4096];
            let mut data_len = data_buf.len() as u32;

            // SAFETY: hkey is valid; buffers and lengths match their allocated capacities.
            let enum_status = unsafe {
                RegEnumValueW(
                    hkey,
                    index,
                    name_buf.as_mut_ptr(),
                    &mut name_len,
                    std::ptr::null_mut(),
                    &mut value_type,
                    data_buf.as_mut_ptr(),
                    &mut data_len,
                )
            };

            if enum_status == ERROR_NO_MORE_ITEMS {
                break;
            }
            if enum_status != ERROR_SUCCESS {
                index = index.saturating_add(1);
                continue;
            }

            if value_type == REG_SZ || value_type == REG_EXPAND_SZ {
                let name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
                let u16_count = (data_len as usize) / 2;
                let mut wide = Vec::with_capacity(u16_count);
                for chunk in data_buf[..u16_count * 2].chunks_exact(2) {
                    wide.push(u16::from_le_bytes([chunk[0], chunk[1]]));
                }
                while wide.last() == Some(&0) {
                    wide.pop();
                }
                let raw_value = String::from_utf16_lossy(&wide);
                results.push(RegisteredEntry { name, raw_value });
            }

            index = index.saturating_add(1);
        }

        // SAFETY: hkey was opened above and must be closed once.
        unsafe {
            RegCloseKey(hkey);
        }

        Ok(results)
    }
}

#[cfg(all(windows, test))]
pub(crate) fn delete_test_subkey(subkey: &str) -> Result<(), AutostartError> {
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RegDeleteTreeW};

    let subkey_w = to_wide_null(subkey);
    // SAFETY: Deleting only the isolated test subkey under HKCU\Software\OrbitTest\...
    let status = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, subkey_w.as_ptr()) };
    if status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(AutostartError::Registry(format!(
            "RegDeleteTreeW failed for HKCU\\{subkey} (code {status})"
        )))
    }
}
