use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::SinkExt;
use k8s_openapi::api::core::v1::Pod;
use kube::api::{AttachParams, TerminalSize};
use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::{mpsc, oneshot};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalDimensions {
    pub cols: u16,
    pub rows: u16,
}

impl Default for TerminalDimensions {
    fn default() -> Self {
        Self { cols: 80, rows: 24 }
    }
}

impl TerminalDimensions {
    pub fn sanitized(self) -> Self {
        Self {
            cols: self.cols.max(1),
            rows: self.rows.max(1),
        }
    }

    fn to_pty_size(self) -> PtySize {
        let s = self.sanitized();
        PtySize {
            rows: s.rows,
            cols: s.cols,
            pixel_width: 0,
            pixel_height: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenLocalTerminalParams {
    pub session_id: String,
    pub shell: Option<String>,
    pub size: TerminalDimensions,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenPodTerminalParams {
    pub session_id: String,
    pub cluster_id: String,
    pub namespace: String,
    pub pod: String,
    pub container: Option<String>,
    pub size: TerminalDimensions,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalStreamEvent {
    Started {
        session_id: String,
        shell: String,
    },
    Output {
        session_id: String,
        data: Vec<u8>,
    },
    Closed {
        session_id: String,
        exit_code: Option<i32>,
    },
    Error {
        session_id: String,
        message: String,
    },
}

fn find_in_path(exe: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let full = dir.join(exe);
        if full.is_file() {
            return Some(full);
        }
        #[cfg(target_os = "windows")]
        if !exe.ends_with(".exe") {
            let with_exe = dir.join(format!("{exe}.exe"));
            if with_exe.is_file() {
                return Some(with_exe);
            }
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn find_windows_pwsh() -> Option<String> {
    if let Some(path) = find_in_path("pwsh.exe").or_else(|| find_in_path("pwsh")) {
        return Some(path.to_string_lossy().to_string());
    }

    let pf_candidates = [
        ("ProgramFiles", "PowerShell\\7\\pwsh.exe"),
        ("ProgramFiles", "PowerShell\\7-preview\\pwsh.exe"),
        ("ProgramFiles(x86)", "PowerShell\\7\\pwsh.exe"),
        ("ProgramFiles(x86)", "PowerShell\\7-preview\\pwsh.exe"),
        ("ProgramW6432", "PowerShell\\7\\pwsh.exe"),
    ];
    for (env_var, rel_path) in pf_candidates {
        if let Some(base) = std::env::var_os(env_var) {
            let full = PathBuf::from(base).join(rel_path);
            if full.is_file() {
                return Some(full.to_string_lossy().to_string());
            }
        }
    }

    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
        let base = PathBuf::from(local_app_data);
        for candidate in [
            base.join("Programs").join("PowerShell").join("7").join("pwsh.exe"),
            base.join("Programs")
                .join("PowerShell")
                .join("7-preview")
                .join("pwsh.exe"),
            base.join("Microsoft").join("WindowsApps").join("pwsh.exe"),
        ] {
            if candidate.is_file() {
                return Some(candidate.to_string_lossy().to_string());
            }
        }
    }

    if let Some(user_profile) = std::env::var_os("USERPROFILE") {
        let scoop_shim = PathBuf::from(user_profile)
            .join("scoop")
            .join("shims")
            .join("pwsh.exe");
        if scoop_shim.is_file() {
            return Some(scoop_shim.to_string_lossy().to_string());
        }
    }
    if let Some(prog_data) = std::env::var_os("ProgramData") {
        let choco_bin = PathBuf::from(prog_data)
            .join("chocolatey")
            .join("bin")
            .join("pwsh.exe");
        if choco_bin.is_file() {
            return Some(choco_bin.to_string_lossy().to_string());
        }
    }

    None
}

#[cfg(target_os = "windows")]
fn find_windows_powershell() -> Option<String> {
    if let Some(path) = find_in_path("powershell.exe").or_else(|| find_in_path("powershell")) {
        return Some(path.to_string_lossy().to_string());
    }
    if let Some(sys_root) = std::env::var_os("SystemRoot") {
        let full = PathBuf::from(sys_root)
            .join("System32")
            .join("WindowsPowerShell")
            .join("v1.0")
            .join("powershell.exe");
        if full.is_file() {
            return Some(full.to_string_lossy().to_string());
        }
    }
    Some("powershell.exe".to_string())
}

#[cfg(target_os = "windows")]
fn find_windows_cmd() -> Option<String> {
    if let Some(comspec) = std::env::var_os("COMSPEC") {
        let p = PathBuf::from(comspec);
        if p.is_file() {
            return Some(p.to_string_lossy().to_string());
        }
    }
    if let Some(sys_root) = std::env::var_os("SystemRoot") {
        let full = PathBuf::from(sys_root).join("System32").join("cmd.exe");
        if full.is_file() {
            return Some(full.to_string_lossy().to_string());
        }
    }
    find_in_path("cmd.exe")
        .map(|p| p.to_string_lossy().to_string())
        .or_else(|| Some("cmd.exe".to_string()))
}

pub fn detect_default_shell() -> String {
    #[cfg(target_os = "windows")]
    {
        if let Some(pwsh) = find_windows_pwsh() {
            return pwsh;
        }
        if let Some(ps) = find_windows_powershell() {
            return ps;
        }
        find_windows_cmd().unwrap_or_else(|| "cmd.exe".to_string())
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Ok(shell) = std::env::var("SHELL")
            && !shell.trim().is_empty()
            && Path::new(&shell).is_file()
        {
            return shell;
        }
        for fallback in [
            "/bin/zsh",
            "/bin/bash",
            "/usr/bin/zsh",
            "/usr/bin/bash",
            "/bin/sh",
        ] {
            if Path::new(fallback).is_file() {
                return fallback.to_string();
            }
        }
        "/bin/sh".to_string()
    }
}

pub fn is_allowed_shell(shell: &str) -> bool {
    const ALLOWED_SHELLS: &[&str] = &[
        "pwsh",
        "pwsh.exe",
        "powershell",
        "powershell.exe",
        "cmd",
        "cmd.exe",
        "bash",
        "zsh",
        "sh",
        "fish",
    ];
    let file_name = Path::new(shell)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(shell);
    ALLOWED_SHELLS
        .iter()
        .any(|allowed| allowed.eq_ignore_ascii_case(file_name))
}

pub fn resolve_shell(req_shell: Option<String>, config_shell: Option<String>) -> String {
    let chosen = req_shell
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && is_allowed_shell(s))
        .or_else(|| {
            config_shell
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty() && is_allowed_shell(s))
        });

    let Some(shell) = chosen else {
        return detect_default_shell();
    };

    #[cfg(target_os = "windows")]
    {
        let path = Path::new(&shell);
        if path.is_file() || find_in_path(&shell).is_some() {
            return shell;
        }
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&shell);
        let lower = file_name.to_ascii_lowercase();
        if lower == "pwsh" || lower == "pwsh.exe" {
            if let Some(resolved) = find_windows_pwsh() {
                return resolved;
            }
        } else if lower == "powershell" || lower == "powershell.exe" {
            if let Some(resolved) = find_windows_powershell() {
                return resolved;
            }
        } else if (lower == "cmd" || lower == "cmd.exe")
            && let Some(resolved) = find_windows_cmd()
        {
            return resolved;
        }
        shell
    }
    #[cfg(not(target_os = "windows"))]
    {
        if Path::new(&shell).is_file() {
            shell
        } else if let Some(in_path) = find_in_path(&shell) {
            in_path.to_string_lossy().to_string()
        } else {
            shell
        }
    }
}

enum SessionHandle {
    Local {
        writer: Arc<Mutex<Box<dyn Write + Send>>>,
        master: Arc<Mutex<Box<dyn MasterPty + Send>>>,
        child: Arc<Mutex<Box<dyn portable_pty::Child + Send>>>,
        stop_flag: Arc<AtomicBool>,
        last_size: Mutex<TerminalDimensions>,
    },
    Pod {
        cluster_id: String,
        stdin_tx: mpsc::UnboundedSender<Vec<u8>>,
        resize_tx: mpsc::UnboundedSender<TerminalDimensions>,
        cancel_tx: Option<oneshot::Sender<()>>,
        last_size: Mutex<TerminalDimensions>,
    },
}

impl SessionHandle {
    fn is_pod(&self) -> bool {
        matches!(self, Self::Pod { .. })
    }

    fn pod_cluster_id(&self) -> Option<&str> {
        match self {
            Self::Pod { cluster_id, .. } => Some(cluster_id.as_str()),
            Self::Local { .. } => None,
        }
    }

    fn terminate(&mut self) {
        match self {
            Self::Local {
                child, stop_flag, ..
            } => {
                stop_flag.store(true, Ordering::SeqCst);
                if let Ok(mut c) = child.lock() {
                    let _ = c.kill();
                }
            }
            Self::Pod { cancel_tx, .. } => {
                if let Some(cancel) = cancel_tx.take() {
                    let _ = cancel.send(());
                }
            }
        }
    }
}

#[derive(Default)]
pub struct TerminalSessionManager {
    sessions: HashMap<String, SessionHandle>,
}

impl Drop for TerminalSessionManager {
    fn drop(&mut self) {
        self.close_all();
    }
}

impl TerminalSessionManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn has_session(&self, session_id: &str) -> bool {
        self.sessions.contains_key(session_id)
    }

    pub fn open_local(
        &mut self,
        params: OpenLocalTerminalParams,
        config_shell: Option<String>,
        tx: UnboundedSender<TerminalStreamEvent>,
    ) {
        self.close_session(&params.session_id);

        let sanitized_size = params.size.sanitized();
        let pty_system = native_pty_system();
        let pair = match pty_system.openpty(sanitized_size.to_pty_size()) {
            Ok(pair) => pair,
            Err(err) => {
                let _ = tx.send(TerminalStreamEvent::Error {
                    session_id: params.session_id,
                    message: format!("Failed to create local PTY: {err}"),
                });
                return;
            }
        };

        let shell = resolve_shell(params.shell, config_shell);
        let cmd = CommandBuilder::new(&shell);
        let child = match pair.slave.spawn_command(cmd) {
            Ok(child) => child,
            Err(err) => {
                let _ = tx.send(TerminalStreamEvent::Error {
                    session_id: params.session_id,
                    message: format!("Failed to spawn shell '{shell}': {err}"),
                });
                return;
            }
        };
        drop(pair.slave);

        let child_arc: Arc<Mutex<Box<dyn portable_pty::Child + Send>>> =
            Arc::new(Mutex::new(child));

        let mut reader = match pair.master.try_clone_reader() {
            Ok(reader) => reader,
            Err(err) => {
                if let Ok(mut c) = child_arc.lock() {
                    let _ = c.kill();
                }
                let _ = tx.send(TerminalStreamEvent::Error {
                    session_id: params.session_id,
                    message: format!("Failed to clone PTY reader: {err}"),
                });
                return;
            }
        };

        let writer = match pair.master.take_writer() {
            Ok(writer) => Arc::new(Mutex::new(writer)),
            Err(err) => {
                if let Ok(mut c) = child_arc.lock() {
                    let _ = c.kill();
                }
                let _ = tx.send(TerminalStreamEvent::Error {
                    session_id: params.session_id,
                    message: format!("Failed to take PTY writer: {err}"),
                });
                return;
            }
        };

        let master = Arc::new(Mutex::new(pair.master));
        let stop_flag = Arc::new(AtomicBool::new(false));

        self.sessions.insert(
            params.session_id.clone(),
            SessionHandle::Local {
                writer,
                master,
                child: Arc::clone(&child_arc),
                stop_flag: Arc::clone(&stop_flag),
                last_size: Mutex::new(sanitized_size),
            },
        );

        let display_shell = Path::new(&shell)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&shell)
            .to_string();

        let _ = tx.send(TerminalStreamEvent::Started {
            session_id: params.session_id.clone(),
            shell: display_shell,
        });

        let sid_for_read = params.session_id.clone();
        let tx_for_read = tx.clone();
        let stop_for_read = Arc::clone(&stop_flag);
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        if stop_for_read.load(Ordering::Relaxed) {
                            break;
                        }
                        if tx_for_read
                            .send(TerminalStreamEvent::Output {
                                session_id: sid_for_read.clone(),
                                data: buf[..n].to_vec(),
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });

        let sid_for_wait = params.session_id;
        std::thread::spawn(move || {
            let exit_code = loop {
                if stop_flag.load(Ordering::Relaxed) {
                    return;
                }
                match child_arc.lock() {
                    Ok(mut c) => match c.try_wait() {
                        Ok(Some(status)) => break Some(status.exit_code() as i32),
                        Ok(None) => {}
                        Err(_) => break None,
                    },
                    Err(_) => break None,
                }
                std::thread::sleep(Duration::from_millis(50));
            };

            // Allow reader thread to flush trailing output before emitting Closed
            std::thread::sleep(Duration::from_millis(40));
            if !stop_flag.load(Ordering::Relaxed) {
                let _ = tx.send(TerminalStreamEvent::Closed {
                    session_id: sid_for_wait,
                    exit_code,
                });
            }
        });
    }

    pub fn open_pod(
        &mut self,
        client: kube::Client,
        params: OpenPodTerminalParams,
        tx: UnboundedSender<TerminalStreamEvent>,
    ) {
        self.close_session(&params.session_id);

        let initial_size = params.size.sanitized();
        let (stdin_tx, mut stdin_rx) = mpsc::unbounded_channel::<Vec<u8>>();
        let (resize_tx, mut resize_rx) = mpsc::unbounded_channel::<TerminalDimensions>();
        let (cancel_tx, mut cancel_rx) = oneshot::channel::<()>();

        self.sessions.insert(
            params.session_id.clone(),
            SessionHandle::Pod {
                cluster_id: params.cluster_id,
                stdin_tx,
                resize_tx,
                cancel_tx: Some(cancel_tx),
                last_size: Mutex::new(initial_size),
            },
        );

        tokio::spawn(async move {
            let pods_api: kube::Api<Pod> = kube::Api::namespaced(client, &params.namespace);
            let mut attach_params = AttachParams::default()
                .stdin(true)
                .stdout(true)
                .stderr(false)
                .tty(true);
            if let Some(ref container) = params.container {
                attach_params = attach_params.container(container);
            }

            let exec_result = tokio::select! {
                _ = &mut cancel_rx => return,
                res = async {
                    match pods_api.exec(&params.pod, vec!["/bin/sh"], &attach_params).await {
                        Ok(proc) => Ok((proc, "/bin/sh")),
                        Err(_) => pods_api
                            .exec(&params.pod, vec!["/bin/bash"], &attach_params)
                            .await
                            .map(|proc| (proc, "/bin/bash")),
                    }
                } => res,
            };

            let (mut attached, shell_name) = match exec_result {
                Ok(pair) => pair,
                Err(err) => {
                    let _ = tx.send(TerminalStreamEvent::Error {
                        session_id: params.session_id,
                        message: format!("Failed to exec into pod {}: {err}", params.pod),
                    });
                    return;
                }
            };

            let _ = tx.send(TerminalStreamEvent::Started {
                session_id: params.session_id.clone(),
                shell: shell_name.to_string(),
            });

            if let Some(mut size_writer) = attached.terminal_size() {
                let _ = size_writer
                    .send(TerminalSize {
                        width: initial_size.cols,
                        height: initial_size.rows,
                    })
                    .await;
                tokio::spawn(async move {
                    while let Some(size) = resize_rx.recv().await {
                        let s = size.sanitized();
                        if size_writer
                            .send(TerminalSize {
                                width: s.cols,
                                height: s.rows,
                            })
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                });
            }

            if let Some(mut stdin) = attached.stdin() {
                tokio::spawn(async move {
                    while let Some(data) = stdin_rx.recv().await {
                        if stdin.write_all(&data).await.is_err() {
                            break;
                        }
                        let _ = stdin.flush().await;
                    }
                });
            }

            let (done_tx, mut done_rx) = oneshot::channel::<()>();
            if let Some(mut stdout) = attached.stdout() {
                let sid = params.session_id.clone();
                let tx_out = tx.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    loop {
                        match stdout.read(&mut buf).await {
                            Ok(0) => break,
                            Ok(n) => {
                                if tx_out
                                    .send(TerminalStreamEvent::Output {
                                        session_id: sid.clone(),
                                        data: buf[..n].to_vec(),
                                    })
                                    .is_err()
                                {
                                    break;
                                }
                            }
                            Err(_) => break,
                        }
                    }
                    let _ = done_tx.send(());
                });
            } else {
                let _ = done_tx.send(());
            }

            tokio::select! {
                _ = &mut done_rx => {
                    let _ = tx.send(TerminalStreamEvent::Closed {
                        session_id: params.session_id,
                        exit_code: None,
                    });
                }
                _ = &mut cancel_rx => {
                    attached.abort();
                }
            }
        });
    }

    pub fn send_input(&self, session_id: &str, data: Vec<u8>) {
        let Some(handle) = self.sessions.get(session_id) else {
            return;
        };
        match handle {
            SessionHandle::Local { writer, .. } => {
                if let Ok(mut w) = writer.lock() {
                    let _ = w.write_all(&data);
                    let _ = w.flush();
                }
            }
            SessionHandle::Pod { stdin_tx, .. } => {
                let _ = stdin_tx.send(data);
            }
        }
    }

    pub fn resize(&self, session_id: &str, size: TerminalDimensions) {
        let Some(handle) = self.sessions.get(session_id) else {
            return;
        };
        let sanitized = size.sanitized();
        match handle {
            SessionHandle::Local {
                master, last_size, ..
            } => {
                if let Ok(mut last) = last_size.lock() {
                    if *last == sanitized {
                        return;
                    }
                    *last = sanitized;
                }
                if let Ok(m) = master.lock() {
                    let _ = m.resize(sanitized.to_pty_size());
                }
            }
            SessionHandle::Pod {
                resize_tx,
                last_size,
                ..
            } => {
                if let Ok(mut last) = last_size.lock() {
                    if *last == sanitized {
                        return;
                    }
                    *last = sanitized;
                }
                let _ = resize_tx.send(sanitized);
            }
        }
    }

    pub fn close_session(&mut self, session_id: &str) {
        if let Some(mut handle) = self.sessions.remove(session_id) {
            handle.terminate();
        }
    }

    pub fn has_pod_sessions_for_cluster(&self, cluster_id: &str) -> bool {
        self.sessions
            .values()
            .any(|handle| handle.pod_cluster_id() == Some(cluster_id))
    }

    pub fn close_pod_sessions_for_cluster(&mut self, cluster_id: &str) -> Vec<String> {
        let pod_ids: Vec<String> = self
            .sessions
            .iter()
            .filter(|(_, handle)| handle.pod_cluster_id() == Some(cluster_id))
            .map(|(id, _)| id.clone())
            .collect();
        for id in &pod_ids {
            if let Some(mut handle) = self.sessions.remove(id) {
                handle.terminate();
            }
        }
        pod_ids
    }

    pub fn close_all_pod_sessions(&mut self) -> Vec<String> {
        let pod_ids: Vec<String> = self
            .sessions
            .iter()
            .filter(|(_, handle)| handle.is_pod())
            .map(|(id, _)| id.clone())
            .collect();
        for id in &pod_ids {
            if let Some(mut handle) = self.sessions.remove(id) {
                handle.terminate();
            }
        }
        pod_ids
    }

    pub fn close_all(&mut self) {
        for (_, mut handle) in self.sessions.drain() {
            handle.terminate();
        }
    }

    #[cfg(test)]
    pub(crate) fn insert_mock_pod_session(&mut self, session_id: String, cluster_id: &str) {
        let (stdin_tx, _stdin_rx) = mpsc::unbounded_channel();
        let (resize_tx, _resize_rx) = mpsc::unbounded_channel();
        let (cancel_tx, _cancel_rx) = oneshot::channel();
        self.sessions.insert(
            session_id,
            SessionHandle::Pod {
                cluster_id: cluster_id.to_string(),
                stdin_tx,
                resize_tx,
                cancel_tx: Some(cancel_tx),
                last_size: Mutex::new(TerminalDimensions::default()),
            },
        );
    }
}

#[cfg(test)]
#[path = "tests/terminal.rs"]
mod tests;
