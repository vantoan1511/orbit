use std::sync::Mutex;

use orbit_core::config::OrbitConfig;
use tokio::sync::mpsc;

pub const DEFAULT_INSTANCE_ID: &str = "vantoan1511.orbit.single-instance";

static ACTIVE_GUARD: Mutex<Option<SingleInstanceGuard>> = Mutex::new(None);

/// Holds OS-level single-instance ownership and stops the activation listener on drop.
#[derive(Debug)]
pub struct SingleInstanceGuard {
    _inner: platform::PlatformGuard,
}

/// Result of attempting to acquire single-instance ownership at startup.
#[derive(Debug)]
pub enum SingleInstanceOutcome {
    Primary {
        guard: SingleInstanceGuard,
        activation_rx: mpsc::UnboundedReceiver<()>,
    },
    Secondary {
        signaled: bool,
    },
    Bypassed,
}

/// Returns `true` when single-instance enforcement should be active for the given dev-mode state.
pub fn should_enforce_single_instance_for(is_dev_mode: bool) -> bool {
    !is_dev_mode
}

/// Returns `true` when single-instance enforcement should be active for the current process.
pub fn should_enforce_single_instance() -> bool {
    should_enforce_single_instance_for(OrbitConfig::is_dev_mode())
}

/// Returns `true` when a secondary launch should wake and focus the running primary window.
pub fn should_signal_existing_instance(hidden_launch: bool) -> bool {
    !hidden_launch
}

/// Acquires the default Orbit single-instance lock unless bypassed in dev mode.
pub fn acquire_default(signal_existing: bool) -> Result<SingleInstanceOutcome, String> {
    if !should_enforce_single_instance() {
        return Ok(SingleInstanceOutcome::Bypassed);
    }
    acquire_with_id(DEFAULT_INSTANCE_ID, signal_existing)
}

/// Acquires single-instance ownership for a specific instance identifier.
pub fn acquire_with_id(
    instance_id: &str,
    signal_existing: bool,
) -> Result<SingleInstanceOutcome, String> {
    platform::acquire_with_id(instance_id, signal_existing)
}

/// Registers the process-wide active guard so updater relaunch and shutdown can release it early.
pub fn install_active_guard(guard: SingleInstanceGuard) {
    let previous = {
        let mut slot = ACTIVE_GUARD.lock().unwrap_or_else(|e| e.into_inner());
        slot.replace(guard)
    };
    drop(previous);
}

/// Releases the active single-instance guard if one is installed.
pub fn release_active_guard() {
    let guard = {
        let mut slot = ACTIVE_GUARD.lock().unwrap_or_else(|e| e.into_inner());
        slot.take()
    };
    drop(guard);
}

#[cfg(target_os = "windows")]
mod platform {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::sync::Arc;
    use std::thread::JoinHandle;

    use tokio::sync::mpsc;
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_OBJECT_0,
    };
    use windows_sys::Win32::System::Threading::{
        CreateEventW, CreateMutexW, INFINITE, SetEvent, WaitForMultipleObjects,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};

    use super::{SingleInstanceGuard, SingleInstanceOutcome};

    #[derive(Debug)]
    struct SendHandle(HANDLE);

    // SAFETY: Win32 kernel object handles (named mutexes and events) are process-wide
    // and safe to transfer across threads and signal concurrently while owned via RAII/Arc.
    unsafe impl Send for SendHandle {}
    // SAFETY: Win32 event handles support concurrent `WaitForMultipleObjects` and `SetEvent`.
    unsafe impl Sync for SendHandle {}

    impl SendHandle {
        fn raw(&self) -> HANDLE {
            self.0
        }
    }

    impl Drop for SendHandle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: `self.0` is an owned Win32 kernel handle created by this module.
                unsafe {
                    let _ = CloseHandle(self.0);
                }
            }
        }
    }

    #[derive(Debug)]
    pub(super) struct PlatformGuard {
        _mutex: SendHandle,
        shutdown_event: Arc<SendHandle>,
        listener_thread: Option<JoinHandle<()>>,
    }

    impl Drop for PlatformGuard {
        fn drop(&mut self) {
            // SAFETY: `shutdown_event` is a valid owned Win32 event handle.
            unsafe {
                let _ = SetEvent(self.shutdown_event.raw());
            }
            if let Some(handle) = self.listener_thread.take() {
                let _ = handle.join();
            }
        }
    }

    fn to_wide_null(value: &str) -> Vec<u16> {
        OsStr::new(value)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    pub(super) fn acquire_with_id(
        instance_id: &str,
        signal_existing_instance: bool,
    ) -> Result<SingleInstanceOutcome, String> {
        let mutex_name = to_wide_null(&format!("Local\\{instance_id}"));
        let event_name = to_wide_null(&format!("Local\\{instance_id}.activate"));

        // Create or open the named activation event BEFORE the mutex so a secondary launch
        // arriving immediately after primary mutex creation can never miss the event handle.
        // SAFETY: `event_name` is a valid NUL-terminated UTF-16 string.
        let raw_activate = unsafe { CreateEventW(std::ptr::null(), 0, 0, event_name.as_ptr()) };
        if raw_activate.is_null() {
            // SAFETY: `GetLastError` reads the calling thread's last-error code.
            let err = unsafe { GetLastError() };
            return Err(format!(
                "CreateEventW(activate) failed with Win32 error {err}"
            ));
        }
        let activate_event = SendHandle(raw_activate);

        // SAFETY: `mutex_name` is a valid NUL-terminated UTF-16 string.
        let raw_mutex = unsafe { CreateMutexW(std::ptr::null(), 0, mutex_name.as_ptr()) };
        // SAFETY: `GetLastError` reads the calling thread's last-error code.
        let last_err = unsafe { GetLastError() };
        if raw_mutex.is_null() {
            return Err(format!("CreateMutexW failed with Win32 error {last_err}"));
        }
        let mutex = SendHandle(raw_mutex);

        if last_err == ERROR_ALREADY_EXISTS {
            drop(mutex);
            let signaled = if signal_existing_instance {
                // SAFETY: `ASFW_ANY` is a documented Win32 constant permitting the primary
                // instance to take foreground focus; `activate_event` is a valid owned handle.
                unsafe {
                    let _ = AllowSetForegroundWindow(ASFW_ANY);
                    SetEvent(activate_event.raw()) != 0
                }
            } else {
                false
            };
            return Ok(SingleInstanceOutcome::Secondary { signaled });
        }

        // SAFETY: Creating an unnamed manual-reset event with default security attributes.
        let raw_shutdown = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
        if raw_shutdown.is_null() {
            // SAFETY: `GetLastError` reads the calling thread's last-error code.
            let err = unsafe { GetLastError() };
            return Err(format!(
                "CreateEventW(shutdown) failed with Win32 error {err}"
            ));
        }
        let shutdown_event = Arc::new(SendHandle(raw_shutdown));
        let shutdown_for_thread = Arc::clone(&shutdown_event);

        let (tx, activation_rx) = mpsc::unbounded_channel();
        let listener_thread = std::thread::Builder::new()
            .name("orbit-single-instance".to_string())
            .spawn(move || {
                let handles = [activate_event.raw(), shutdown_for_thread.raw()];
                loop {
                    // SAFETY: Both handles remain live for the duration of the loop;
                    // `activate_event` is owned here and `shutdown_for_thread` is held via `Arc`.
                    let wait = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) };
                    if wait == WAIT_OBJECT_0 {
                        let _ = tx.send(());
                    } else {
                        break;
                    }
                }
            })
            .map_err(|err| format!("Failed to spawn single-instance listener thread: {err}"))?;

        Ok(SingleInstanceOutcome::Primary {
            guard: SingleInstanceGuard {
                _inner: PlatformGuard {
                    _mutex: mutex,
                    shutdown_event,
                    listener_thread: Some(listener_thread),
                },
            },
            activation_rx,
        })
    }
}

#[cfg(not(target_os = "windows"))]
mod platform {
    use std::io::{ErrorKind, Read, Write};
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread::JoinHandle;
    use std::time::Duration;

    use tokio::sync::mpsc;

    use super::{SingleInstanceGuard, SingleInstanceOutcome};

    const CMD_ACTIVATE: u8 = b'A';
    const CLIENT_READ_TIMEOUT: Duration = Duration::from_millis(500);
    const MAX_BIND_ATTEMPTS: usize = 3;

    #[derive(Debug)]
    pub(super) struct PlatformGuard {
        socket_path: PathBuf,
        shutting_down: Arc<AtomicBool>,
        listener_thread: Option<JoinHandle<()>>,
    }

    impl Drop for PlatformGuard {
        fn drop(&mut self) {
            self.shutting_down.store(true, Ordering::SeqCst);
            // Wake the blocking `accept()` loop; `shutting_down` terminates it without
            // exposing a shutdown command over the socket wire protocol.
            let _ = UnixStream::connect(&self.socket_path);
            if let Some(handle) = self.listener_thread.take() {
                let _ = handle.join();
            }
            let _ = std::fs::remove_file(&self.socket_path);
        }
    }

    fn sanitize_segment(value: &str) -> String {
        value
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                    c
                } else {
                    '_'
                }
            })
            .collect()
    }

    pub(crate) fn socket_path(instance_id: &str) -> PathBuf {
        let sanitized = sanitize_segment(instance_id);
        if let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR")
            && !runtime_dir.trim().is_empty()
        {
            return PathBuf::from(runtime_dir).join(format!("{sanitized}.sock"));
        }
        let user = std::env::var("USER")
            .or_else(|_| std::env::var("LOGNAME"))
            .ok()
            .map(|u| sanitize_segment(&u))
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| "user".to_string());
        std::env::temp_dir().join(format!("{sanitized}-{user}.sock"))
    }

    fn bind_or_probe(
        socket_path: &Path,
        signal_existing_instance: bool,
    ) -> Result<Result<UnixListener, SingleInstanceOutcome>, String> {
        for _ in 0..MAX_BIND_ATTEMPTS {
            match UnixListener::bind(socket_path) {
                Ok(listener) => {
                    let _ = std::fs::set_permissions(
                        socket_path,
                        std::fs::Permissions::from_mode(0o600),
                    );
                    return Ok(Ok(listener));
                }
                Err(err) if err.kind() == ErrorKind::AddrInUse => {
                    match UnixStream::connect(socket_path) {
                        Ok(mut stream) => {
                            let signaled = if signal_existing_instance {
                                stream.write_all(&[CMD_ACTIVATE]).is_ok()
                            } else {
                                false
                            };
                            return Ok(Err(SingleInstanceOutcome::Secondary { signaled }));
                        }
                        Err(probe_err)
                            if matches!(
                                probe_err.kind(),
                                ErrorKind::ConnectionRefused | ErrorKind::NotFound
                            ) =>
                        {
                            let _ = std::fs::remove_file(socket_path);
                        }
                        Err(probe_err) => {
                            return Err(format!(
                                "Failed to probe existing single-instance socket: {probe_err}"
                            ));
                        }
                    }
                }
                Err(err) => return Err(format!("Failed to bind single-instance socket: {err}")),
            }
        }
        Err("Failed to bind single-instance socket after retrying stale socket cleanup".to_string())
    }

    pub(super) fn acquire_with_id(
        instance_id: &str,
        signal_existing_instance: bool,
    ) -> Result<SingleInstanceOutcome, String> {
        let socket_path = socket_path(instance_id);
        let listener = match bind_or_probe(&socket_path, signal_existing_instance)? {
            Ok(listener) => listener,
            Err(secondary) => return Ok(secondary),
        };

        let shutting_down = Arc::new(AtomicBool::new(false));
        let shutting_down_for_thread = Arc::clone(&shutting_down);
        let (tx, activation_rx) = mpsc::unbounded_channel();
        let listener_thread = std::thread::Builder::new()
            .name("orbit-single-instance".to_string())
            .spawn(move || {
                for incoming in listener.incoming() {
                    if shutting_down_for_thread.load(Ordering::SeqCst) {
                        break;
                    }
                    let Ok(mut stream) = incoming else {
                        break;
                    };
                    let _ = stream.set_read_timeout(Some(CLIENT_READ_TIMEOUT));
                    let mut buf = [0u8; 1];
                    if stream.read_exact(&mut buf).is_ok() && buf[0] == CMD_ACTIVATE {
                        let _ = tx.send(());
                    }
                }
            })
            .map_err(|err| format!("Failed to spawn single-instance listener thread: {err}"))?;

        Ok(SingleInstanceOutcome::Primary {
            guard: SingleInstanceGuard {
                _inner: PlatformGuard {
                    socket_path,
                    shutting_down,
                    listener_thread: Some(listener_thread),
                },
            },
            activation_rx,
        })
    }
}

#[cfg(all(test, not(target_os = "windows")))]
pub(crate) fn unix_socket_path(instance_id: &str) -> std::path::PathBuf {
    platform::socket_path(instance_id)
}

#[cfg(test)]
#[path = "tests/single_instance.rs"]
mod tests;
