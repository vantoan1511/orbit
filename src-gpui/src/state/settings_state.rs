use std::collections::HashMap;

use orbit_core::autostart::AutostartStatusSnapshot;
use orbit_core::config::{
    GlassPreferences, MotionPreferences, NotificationPreferences, OrbitConfig, ProxySettings,
};

/// Typed in-memory settings state hydrated from `OrbitConfig` for the native GPUI shell.
#[derive(Debug, Clone, PartialEq)]
pub struct OrbitSettingsState {
    pub max_log_files: usize,
    pub custom_kubeconfig_paths: Vec<String>,
    pub auto_check_updates: bool,
    pub launch_on_startup: bool,
    pub close_to_tray: bool,
    pub default_terminal_shell: String,
    pub mono_font_family: String,
    pub notification_preferences: NotificationPreferences,
    pub proxy_settings: ProxySettings,
    pub keyboard_shortcuts: HashMap<String, String>,
    pub glass_preferences: GlassPreferences,
    pub motion_preferences: MotionPreferences,
    pub autostart_status: Option<AutostartStatusSnapshot>,

    // Inline editor draft state for Settings pages
    pub kubeconfig_path_draft: String,
    pub kubeconfig_path_error: Option<String>,
    pub editing_shortcut_id: Option<String>,
    pub shortcut_error: Option<String>,
    pub editing_cluster_id: Option<String>,
    pub cluster_alias_draft: String,
    pub cluster_tags_draft: String,
    pub cluster_color_draft: String,
    pub cluster_description_draft: String,
}

impl OrbitSettingsState {
    pub fn from_config(config: &OrbitConfig) -> Self {
        Self {
            max_log_files: config.max_log_files(),
            custom_kubeconfig_paths: config.custom_kubeconfig_paths(),
            auto_check_updates: config.auto_check_updates(),
            launch_on_startup: config.launch_on_startup(),
            close_to_tray: config.close_to_tray(),
            default_terminal_shell: config.default_terminal_shell().unwrap_or_default(),
            mono_font_family: config.mono_font_family().unwrap_or_default(),
            notification_preferences: config.notification_preferences_typed(),
            proxy_settings: config.proxy_settings_typed(),
            keyboard_shortcuts: config.keyboard_shortcuts(),
            glass_preferences: config.glass_preferences_typed(),
            motion_preferences: config.motion_preferences_typed(),
            autostart_status: None,
            kubeconfig_path_draft: String::new(),
            kubeconfig_path_error: None,
            editing_shortcut_id: None,
            shortcut_error: None,
            editing_cluster_id: None,
            cluster_alias_draft: String::new(),
            cluster_tags_draft: String::new(),
            cluster_color_draft: String::new(),
            cluster_description_draft: String::new(),
        }
    }
}

impl Default for OrbitSettingsState {
    fn default() -> Self {
        Self::from_config(&OrbitConfig::default())
    }
}
