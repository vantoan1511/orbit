use std::collections::HashMap;

use gpui::{Context, KeyDownEvent, Window};
use orbit_core::config::{
    GlassPreferences, MAX_MAX_LOG_FILES, MIN_MAX_LOG_FILES, MotionPreferences,
    NotificationPreferences, ProxySettings,
};
use orbit_core::kubernetes::models::ClusterCustomization;

use crate::app::OrbitShell;
use crate::state::{
    ClusterBridgeCommand, ORBIT_SHORTCUT_DEFINITIONS, SettingsSaveTarget, ShortcutCaptureOutcome,
    apply_orbit_keybindings, detect_shortcut_conflict, format_captured_keystroke,
    normalize_shortcut_binding,
};
use crate::theme::{DEFAULT_MONO_FONT_FAMILY, OrbitTheme, kit_bridge::sync_kit_theme};

fn canonical_mono_font_family(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case(DEFAULT_MONO_FONT_FAMILY) {
        String::new()
    } else {
        trimmed.to_string()
    }
}

impl OrbitShell {
    pub(crate) fn apply_mono_font_theme(font_family: &str, cx: &mut gpui::App) {
        let trimmed = font_family.trim();
        let updated =
            OrbitTheme::get(cx).with_mono_font_family((!trimmed.is_empty()).then_some(trimmed));
        sync_kit_theme(&updated, cx);
        crate::theme::ui_bridge::sync_ui_theme(&updated, cx);
        cx.set_global(updated);
    }

    pub(crate) fn apply_motion_theme(prefs: &MotionPreferences, cx: &mut gpui::App) {
        let updated = OrbitTheme::get(cx).with_motion_preferences(prefs);
        sync_kit_theme(&updated, cx);
        crate::theme::ui_bridge::sync_ui_theme(&updated, cx);
        cx.set_global(updated);
    }

    pub(crate) fn set_glass_preferences(
        &mut self,
        preferences: GlassPreferences,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sanitized = preferences.sanitized();
        if self.settings.glass_preferences == sanitized {
            return;
        }
        let previous = self.settings.glass_preferences.clone();
        self.optimistic_settings.begin_glass_preferences(previous);
        self.pending_glass_rollback = None;
        self.settings.glass_preferences = sanitized.clone();
        let updated = OrbitTheme::get(cx).with_glass_preferences(&sanitized);
        self.apply_shell_theme(updated, window, cx);
        self.settings_error = None;
        let _ = self
            .command_tx
            .send(ClusterBridgeCommand::SaveGlassPreferences {
                preferences: sanitized,
            });
        cx.notify();
    }

    pub(crate) fn set_motion_preferences(
        &mut self,
        preferences: MotionPreferences,
        cx: &mut Context<Self>,
    ) {
        let sanitized = preferences.sanitized();
        if self.settings.motion_preferences == sanitized {
            return;
        }
        let previous = self.settings.motion_preferences.clone();
        self.optimistic_settings.begin_motion_preferences(previous);
        self.settings.motion_preferences = sanitized.clone();
        Self::apply_motion_theme(&sanitized, cx);
        self.settings_error = None;
        let _ = self
            .command_tx
            .send(ClusterBridgeCommand::SaveMotionPreferences {
                preferences: sanitized,
            });
        cx.notify();
    }
    pub(crate) fn set_max_log_files(&mut self, value: usize, cx: &mut Context<Self>) {
        let clamped = value.clamp(MIN_MAX_LOG_FILES, MAX_MAX_LOG_FILES);
        if self.settings.max_log_files == clamped {
            return;
        }
        let previous = self.settings.max_log_files;
        self.optimistic_settings.begin_max_log_files(previous);
        self.settings.max_log_files = clamped;
        self.settings_error = None;
        let _ = self
            .command_tx
            .send(ClusterBridgeCommand::SaveMaxLogFiles {
                max_log_files: clamped,
            });
        cx.notify();
    }

    pub(crate) fn set_custom_kubeconfig_paths(
        &mut self,
        paths: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        let mut seen = std::collections::HashSet::new();
        let cleaned: Vec<String> = paths
            .into_iter()
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty() && seen.insert(p.clone()))
            .collect();
        if self.settings.custom_kubeconfig_paths == cleaned {
            return;
        }
        let previous = self.settings.custom_kubeconfig_paths.clone();
        self.optimistic_settings
            .begin_custom_kubeconfig_paths(previous);
        self.settings.custom_kubeconfig_paths = cleaned.clone();
        self.settings.kubeconfig_path_error = None;
        self.settings_error = None;
        let _ = self
            .command_tx
            .send(ClusterBridgeCommand::SaveCustomKubeconfigPaths { paths: cleaned });
        cx.notify();
    }

    pub(crate) fn add_custom_kubeconfig_path(&mut self, raw: &str, cx: &mut Context<Self>) {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            self.settings.kubeconfig_path_error =
                Some("Enter a kubeconfig file path before adding.".to_string());
            cx.notify();
            return;
        }
        if self
            .settings
            .custom_kubeconfig_paths
            .iter()
            .any(|existing| existing == trimmed)
        {
            self.settings.kubeconfig_path_error =
                Some("That kubeconfig path is already configured.".to_string());
            cx.notify();
            return;
        }
        let mut next = self.settings.custom_kubeconfig_paths.clone();
        next.push(trimmed.to_string());
        self.settings.kubeconfig_path_draft.clear();
        self.set_custom_kubeconfig_paths(next, cx);
    }

    pub(crate) fn remove_custom_kubeconfig_path(&mut self, path: &str, cx: &mut Context<Self>) {
        let next: Vec<String> = self
            .settings
            .custom_kubeconfig_paths
            .iter()
            .filter(|existing| existing.as_str() != path)
            .cloned()
            .collect();
        self.set_custom_kubeconfig_paths(next, cx);
    }

    pub(crate) fn set_auto_check_updates(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.settings.auto_check_updates == enabled {
            return;
        }
        let previous = self.settings.auto_check_updates;
        self.optimistic_settings.begin_auto_check_updates(previous);
        self.settings.auto_check_updates = enabled;
        self.settings_error = None;
        let _ = self
            .command_tx
            .send(ClusterBridgeCommand::SaveAutoCheckUpdates { enabled });
        cx.notify();
    }

    pub(crate) fn set_launch_on_startup(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.settings.launch_on_startup == enabled {
            return;
        }
        let previous = self.settings.launch_on_startup;
        self.optimistic_settings.begin_launch_on_startup(previous);
        self.settings.launch_on_startup = enabled;
        self.settings_error = None;
        let _ = self
            .command_tx
            .send(ClusterBridgeCommand::SaveLaunchOnStartup { enabled });
        cx.notify();
    }

    pub(crate) fn set_close_to_tray(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.settings.close_to_tray == enabled {
            return;
        }
        let previous = self.settings.close_to_tray;
        self.optimistic_settings.begin_close_to_tray(previous);
        self.settings.close_to_tray = enabled;
        self.close_to_tray_flag
            .store(enabled, std::sync::atomic::Ordering::SeqCst);
        self.settings_error = None;
        let _ = self
            .command_tx
            .send(ClusterBridgeCommand::SaveCloseToTray { enabled });
        cx.notify();
    }

    pub(crate) fn set_default_terminal_shell(&mut self, shell: String, cx: &mut Context<Self>) {
        let trimmed = shell.trim().to_string();
        if self.settings.default_terminal_shell == trimmed {
            return;
        }
        let previous = self.settings.default_terminal_shell.clone();
        self.optimistic_settings
            .begin_default_terminal_shell(previous);
        self.settings.default_terminal_shell = trimmed.clone();
        self.settings_error = None;
        let _ = self
            .command_tx
            .send(ClusterBridgeCommand::SaveDefaultTerminalShell { shell: trimmed });
        cx.notify();
    }

    pub(crate) fn set_mono_font_family(&mut self, font_family: String, cx: &mut Context<Self>) {
        let canonical = canonical_mono_font_family(&font_family);
        let prev_canonical = canonical_mono_font_family(&self.settings.mono_font_family);
        if prev_canonical == canonical {
            // Preserve raw in-progress whitespace (e.g. typing "Berkeley Mono") without
            // re-applying the theme or dispatching redundant disk saves.
            if self.settings.mono_font_family != font_family {
                self.settings.mono_font_family = font_family;
                cx.notify();
            }
            return;
        }
        self.optimistic_settings
            .begin_mono_font_family(prev_canonical);
        self.settings.mono_font_family = font_family;
        Self::apply_mono_font_theme(&canonical, cx);
        self.settings_error = None;
        let _ = self
            .command_tx
            .send(ClusterBridgeCommand::SaveMonoFontFamily {
                font_family: canonical,
            });
        cx.notify();
    }

    pub(crate) fn set_notification_preferences(
        &mut self,
        preferences: NotificationPreferences,
        cx: &mut Context<Self>,
    ) {
        if self.settings.notification_preferences == preferences {
            return;
        }
        let previous = self.settings.notification_preferences.clone();
        self.optimistic_settings
            .begin_notification_preferences(previous);
        self.settings.notification_preferences = preferences.clone();
        self.action_toast
            .set_notification_preferences(preferences.clone());
        self.settings_error = None;
        let _ = self
            .command_tx
            .send(ClusterBridgeCommand::SaveNotificationPreferences { preferences });
        cx.notify();
    }

    pub(crate) fn set_proxy_settings(&mut self, settings: ProxySettings, cx: &mut Context<Self>) {
        let normalized = ProxySettings {
            enabled: settings.enabled,
            http_proxy: settings.http_proxy.trim().to_string(),
            https_proxy: settings.https_proxy.trim().to_string(),
            no_proxy: settings.no_proxy.trim().to_string(),
        };
        if self.settings.proxy_settings == normalized {
            return;
        }
        let previous = self.settings.proxy_settings.clone();
        self.optimistic_settings.begin_proxy_settings(previous);
        self.settings.proxy_settings = normalized.clone();
        self.settings_error = None;
        let _ = self
            .command_tx
            .send(ClusterBridgeCommand::SaveProxySettings {
                settings: normalized,
            });
        cx.notify();
    }

    pub(crate) fn set_keyboard_shortcuts(
        &mut self,
        shortcuts: HashMap<String, String>,
        cx: &mut Context<Self>,
    ) {
        if self.settings.keyboard_shortcuts == shortcuts {
            return;
        }
        let previous = self.settings.keyboard_shortcuts.clone();
        self.optimistic_settings.begin_keyboard_shortcuts(previous);
        self.settings.keyboard_shortcuts = shortcuts.clone();
        self.settings.shortcut_error = None;
        self.settings_error = None;
        apply_orbit_keybindings(&shortcuts, cx);
        let _ = self
            .command_tx
            .send(ClusterBridgeCommand::SaveKeyboardShortcuts { shortcuts });
        cx.notify();
    }

    pub(crate) fn begin_shortcut_recording(&mut self, id: &str, cx: &mut Context<Self>) {
        self.settings.editing_shortcut_id = Some(id.to_string());
        self.settings.shortcut_error = None;
        cx.notify();
    }

    pub(crate) fn cancel_shortcut_recording(&mut self, cx: &mut Context<Self>) {
        if self.settings.editing_shortcut_id.is_some() || self.settings.shortcut_error.is_some() {
            self.settings.editing_shortcut_id = None;
            self.settings.shortcut_error = None;
            cx.notify();
        }
    }

    pub(crate) fn handle_shortcut_capture_key_down(
        &mut self,
        event: &KeyDownEvent,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.settings.editing_shortcut_id.clone() else {
            return;
        };
        match format_captured_keystroke(&event.keystroke) {
            ShortcutCaptureOutcome::Ignore => {}
            ShortcutCaptureOutcome::Cancel => self.cancel_shortcut_recording(cx),
            ShortcutCaptureOutcome::Captured(binding) => {
                self.update_shortcut_binding(&id, &binding, cx);
            }
        }
    }

    pub(crate) fn update_shortcut_binding(
        &mut self,
        id: &str,
        raw_binding: &str,
        cx: &mut Context<Self>,
    ) {
        let normalized = normalize_shortcut_binding(raw_binding);
        if normalized.is_empty() {
            self.settings.shortcut_error =
                Some("Shortcut binding cannot be empty.".to_string());
            cx.notify();
            return;
        }
        if let Some(conflict) =
            detect_shortcut_conflict(id, &normalized, &self.settings.keyboard_shortcuts)
        {
            self.settings.shortcut_error = Some(format!(
                "Conflicts with \"{}\" ({normalized}). Press another or Esc.",
                conflict.name
            ));
            cx.notify();
            return;
        }
        let is_default = ORBIT_SHORTCUT_DEFINITIONS
            .iter()
            .find(|def| def.id == id)
            .is_some_and(|def| def.default_binding == normalized);
        let mut next = self.settings.keyboard_shortcuts.clone();
        if is_default {
            next.remove(id);
        } else {
            next.insert(id.to_string(), normalized);
        }
        self.settings.editing_shortcut_id = None;
        self.settings.shortcut_error = None;
        let unchanged = next == self.settings.keyboard_shortcuts;
        self.set_keyboard_shortcuts(next, cx);
        if unchanged {
            cx.notify();
        }
    }

    pub(crate) fn reset_shortcut_binding(&mut self, id: &str, cx: &mut Context<Self>) {
        let mut next = self.settings.keyboard_shortcuts.clone();
        next.remove(id);
        self.settings.editing_shortcut_id = None;
        self.settings.shortcut_error = None;
        self.set_keyboard_shortcuts(next, cx);
    }

    pub(crate) fn save_cluster_customization(
        &mut self,
        cluster_id: String,
        customization: ClusterCustomization,
        cx: &mut Context<Self>,
    ) {
        self.optimistic_settings
            .begin_target(SettingsSaveTarget::ClusterCustomization);
        self.settings.editing_cluster_id = None;
        self.settings_error = None;
        let _ = self
            .command_tx
            .send(ClusterBridgeCommand::SaveClusterCustomization {
                cluster_id,
                customization,
            });
        cx.notify();
    }

    pub(crate) fn trigger_app_update_check(&mut self, cx: &mut Context<Self>) {
        if self.install_channel.is_store_managed() {
            return;
        }
        if !self.app_update.begin_check() {
            return;
        }
        let _ = self
            .command_tx
            .send(ClusterBridgeCommand::CheckAppUpdate {
                current_version: env!("CARGO_PKG_VERSION").to_string(),
                manual: true,
            });
        cx.notify();
    }

    pub(crate) fn open_microsoft_store(&self, cx: &mut Context<Self>) {
        let uri = orbit_core::updater::microsoft_store_uri(
            orbit_core::updater::configured_store_product_id(),
        );
        cx.open_url(&uri);
    }
}
