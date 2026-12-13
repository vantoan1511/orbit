use super::backend::{
    AutostartBackend, AutostartBackendKind, AutostartEntry, AutostartError, RegisteredEntry,
};
use super::format_linux_desktop_exec;
use std::path::PathBuf;

/// File-based autostart backend for Linux (`~/.config/autostart/orbit.desktop`)
/// and macOS (`~/Library/LaunchAgents/com.orbit.app.plist`).
#[derive(Debug, Clone)]
pub struct FileAutostartBackend {
    app_name: String,
    path: PathBuf,
    kind: AutostartBackendKind,
}

impl FileAutostartBackend {
    /// Creates a `FileAutostartBackend` targeting an explicit file path and backend kind.
    pub fn for_path(app_name: impl Into<String>, path: PathBuf, kind: AutostartBackendKind) -> Self {
        Self {
            app_name: app_name.into(),
            path,
            kind,
        }
    }

    #[cfg(not(windows))]
    pub fn for_current_platform(app_name: &str) -> Result<Self, AutostartError> {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| AutostartError::Unavailable("HOME environment variable not set".into()))?;
        let slug = app_name.to_lowercase().replace(' ', "-");

        #[cfg(target_os = "macos")]
        {
            let path = home
                .join("Library")
                .join("LaunchAgents")
                .join(format!("com.{slug}.app.plist"));
            Ok(Self {
                app_name: app_name.to_string(),
                path,
                kind: AutostartBackendKind::MacOsLaunchAgent,
            })
        }

        #[cfg(not(target_os = "macos"))]
        {
            let path = home
                .join(".config")
                .join("autostart")
                .join(format!("{slug}.desktop"));
            Ok(Self {
                app_name: app_name.to_string(),
                path,
                kind: AutostartBackendKind::LinuxDesktopEntry,
            })
        }
    }
}

impl AutostartBackend for FileAutostartBackend {
    fn kind(&self) -> AutostartBackendKind {
        self.kind
    }

    fn target_description(&self) -> String {
        self.path.display().to_string()
    }

    fn register(&self, entry: &AutostartEntry) -> Result<(), AutostartError> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| {
                AutostartError::Io(format!("failed to create {}: {e}", parent.display()))
            })?;
        }
        let content = match self.kind {
            AutostartBackendKind::MacOsLaunchAgent => {
                let mut args_xml = format!(
                    "        <string>{}</string>\n",
                    entry.executable.display()
                );
                for arg in &entry.args {
                    args_xml.push_str(&format!("        <string>{arg}</string>\n"));
                }
                format!(
                    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
                     <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
                     <plist version=\"1.0\">\n\
                     <dict>\n\
                         <key>Label</key>\n\
                         <string>{}</string>\n\
                         <key>ProgramArguments</key>\n\
                         <array>\n\
                     {args_xml}\
                         </array>\n\
                         <key>RunAtLoad</key>\n\
                         <true/>\n\
                     </dict>\n\
                     </plist>\n",
                    entry.name
                )
            }
            _ => {
                let exec = format_linux_desktop_exec(&entry.executable, &entry.args);
                format!(
                    "[Desktop Entry]\n\
                     Type=Application\n\
                     Name={}\n\
                     Exec={exec}\n\
                     X-GNOME-Autostart-enabled=true\n",
                    entry.name
                )
            }
        };
        std::fs::write(&self.path, content)
            .map_err(|e| AutostartError::Io(format!("failed to write {}: {e}", self.path.display())))
    }

    fn unregister(&self, _name: &str) -> Result<(), AutostartError> {
        if self.path.exists() {
            std::fs::remove_file(&self.path).map_err(|e| {
                AutostartError::Io(format!("failed to remove {}: {e}", self.path.display()))
            })?;
        }
        Ok(())
    }

    fn list(&self) -> Result<Vec<RegisteredEntry>, AutostartError> {
        if !self.path.exists() {
            return Ok(Vec::new());
        }
        let content = std::fs::read_to_string(&self.path)
            .map_err(|e| AutostartError::Io(format!("failed to read {}: {e}", self.path.display())))?;
        Ok(vec![RegisteredEntry {
            name: self.app_name.clone(),
            raw_value: content,
        }])
    }
}
