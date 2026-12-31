use std::collections::HashMap;

use orbit_core::config::{
    GlassPreferences, MotionPreferences, NotificationPreferences, ProxySettings,
};
use orbit_core::kubernetes::models::ContainerImageInfo;

use super::bridge_types::{BulkWorkloadActionKind, WorkloadActionKind};
use crate::theme::ThemePreset;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PendingMutationKind {
    Scale,
    UpdateImage,
    Restart,
    Delete,
    TriggerCronJob,
}

impl PendingMutationKind {
    pub fn dims_row(self) -> bool {
        matches!(self, Self::Delete)
    }

    pub fn from_workload_action(action: WorkloadActionKind) -> Option<Self> {
        match action {
            WorkloadActionKind::Scale => Some(Self::Scale),
            WorkloadActionKind::UpdateImage => Some(Self::UpdateImage),
            WorkloadActionKind::Restart | WorkloadActionKind::RestartPod => Some(Self::Restart),
            WorkloadActionKind::TriggerCronJob => Some(Self::TriggerCronJob),
            WorkloadActionKind::Delete => Some(Self::Delete),
            WorkloadActionKind::PauseRollout
            | WorkloadActionKind::ResumeRollout
            | WorkloadActionKind::Rollback
            | WorkloadActionKind::CordonNode
            | WorkloadActionKind::UncordonNode => None,
        }
    }

    pub fn from_bulk_action(action: BulkWorkloadActionKind) -> Self {
        match action {
            BulkWorkloadActionKind::Scale { .. } => Self::Scale,
            BulkWorkloadActionKind::Redeploy | BulkWorkloadActionKind::RestartPod => Self::Restart,
            BulkWorkloadActionKind::Delete => Self::Delete,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingsSaveTarget {
    ThemePreset,
    ThemeMode,
    MaxLogFiles,
    CustomKubeconfigPaths,
    AutoCheckUpdates,
    LaunchOnStartup,
    CloseToTray,
    DefaultTerminalShell,
    MonoFontFamily,
    NotificationPreferences,
    ProxySettings,
    KeyboardShortcuts,
    GlassPreferences,
    MotionPreferences,
    ClusterCustomization,
    TableConfig,
    ClusterTableFilters,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct OptimisticResourceKey {
    pub cluster_id: String,
    pub kind: String,
    pub namespace: String,
    pub name: String,
}

impl OptimisticResourceKey {
    pub fn new(
        cluster_id: impl Into<String>,
        kind: impl Into<String>,
        namespace: impl Into<String>,
        name: impl Into<String>,
    ) -> Self {
        Self {
            cluster_id: cluster_id.into(),
            kind: kind.into(),
            namespace: namespace.into(),
            name: name.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum OptimisticSnapshot {
    Scale {
        previous_desired: i32,
    },
    UpdateImage {
        previous_images: Vec<String>,
        previous_containers: Vec<ContainerImageInfo>,
    },
    StatusOnly,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OptimisticMutationEntry {
    pub kind: PendingMutationKind,
    pub snapshot: OptimisticSnapshot,
}

#[derive(Debug, Clone)]
struct PendingMutationRecord {
    entry: OptimisticMutationEntry,
    in_flight: usize,
}

#[derive(Debug, Clone, Default)]
pub struct OptimisticMutationsState {
    /// At most one lane per `PendingMutationKind` per resource key, ordered oldest to newest.
    entries: HashMap<OptimisticResourceKey, Vec<PendingMutationRecord>>,
}

impl OptimisticMutationsState {
    /// Records an in-flight mutation in its per-kind lane. Coalesces rapid same-kind mutations
    /// by preserving the first confirmed non-`StatusOnly` snapshot and incrementing `in_flight`.
    fn begin(
        &mut self,
        key: OptimisticResourceKey,
        kind: PendingMutationKind,
        snapshot: OptimisticSnapshot,
    ) {
        let records = self.entries.entry(key).or_default();
        if let Some(pos) = records.iter().position(|r| r.entry.kind == kind) {
            let mut record = records.remove(pos);
            if matches!(record.entry.snapshot, OptimisticSnapshot::StatusOnly)
                && !matches!(snapshot, OptimisticSnapshot::StatusOnly)
            {
                record.entry.snapshot = snapshot;
            }
            record.in_flight += 1;
            records.push(record);
        } else {
            records.push(PendingMutationRecord {
                entry: OptimisticMutationEntry { kind, snapshot },
                in_flight: 1,
            });
        }
    }

    pub fn begin_scale(&mut self, key: OptimisticResourceKey, previous_desired: i32) {
        self.begin(
            key,
            PendingMutationKind::Scale,
            OptimisticSnapshot::Scale { previous_desired },
        );
    }

    pub fn begin_update_image(
        &mut self,
        key: OptimisticResourceKey,
        previous_images: Vec<String>,
        previous_containers: Vec<ContainerImageInfo>,
    ) {
        self.begin(
            key,
            PendingMutationKind::UpdateImage,
            OptimisticSnapshot::UpdateImage {
                previous_images,
                previous_containers,
            },
        );
    }

    pub fn begin_status_action(&mut self, key: OptimisticResourceKey, kind: PendingMutationKind) {
        self.begin(key, kind, OptimisticSnapshot::StatusOnly);
    }

    fn settle(
        &mut self,
        key: &OptimisticResourceKey,
        kind: PendingMutationKind,
    ) -> Option<OptimisticMutationEntry> {
        let records = self.entries.get_mut(key)?;
        let pos = records.iter().position(|r| r.entry.kind == kind)?;
        if records[pos].in_flight > 1 {
            records[pos].in_flight -= 1;
            return None;
        }
        let removed = records.remove(pos);
        if records.is_empty() {
            self.entries.remove(key);
        }
        Some(removed.entry)
    }

    pub fn confirm(
        &mut self,
        key: &OptimisticResourceKey,
        kind: PendingMutationKind,
    ) -> Option<OptimisticMutationEntry> {
        self.settle(key, kind)
    }

    pub fn rollback(
        &mut self,
        key: &OptimisticResourceKey,
        kind: PendingMutationKind,
    ) -> Option<OptimisticMutationEntry> {
        self.settle(key, kind)
    }

    pub fn pending_for(
        &self,
        key: &OptimisticResourceKey,
        kind: PendingMutationKind,
    ) -> Option<&OptimisticMutationEntry> {
        self.entries
            .get(key)?
            .iter()
            .find(|r| r.entry.kind == kind)
            .map(|r| &r.entry)
    }

    /// Returns `Delete` (or any dimming kind) while active so row dimming is never masked by
    /// concurrent edits; otherwise returns the most recently started remaining lane.
    pub fn pending_kind_for(&self, key: &OptimisticResourceKey) -> Option<PendingMutationKind> {
        let records = self.entries.get(key)?;
        records
            .iter()
            .find(|r| r.entry.kind.dims_row())
            .or_else(|| records.last())
            .map(|r| r.entry.kind)
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

#[derive(Debug, Clone, Default)]
pub struct OptimisticSettingsState {
    previous_theme_preset: Option<ThemePreset>,
    previous_max_log_files: Option<usize>,
    previous_custom_kubeconfig_paths: Option<Vec<String>>,
    previous_auto_check_updates: Option<bool>,
    previous_launch_on_startup: Option<bool>,
    previous_close_to_tray: Option<bool>,
    previous_default_terminal_shell: Option<String>,
    previous_mono_font_family: Option<String>,
    previous_notification_preferences: Option<NotificationPreferences>,
    previous_proxy_settings: Option<ProxySettings>,
    previous_keyboard_shortcuts: Option<HashMap<String, String>>,
    previous_glass_preferences: Option<GlassPreferences>,
    previous_motion_preferences: Option<MotionPreferences>,
    pending_counts: HashMap<SettingsSaveTarget, usize>,
}

impl OptimisticSettingsState {
    pub fn begin_theme_preset(&mut self, previous: ThemePreset) {
        if self.previous_theme_preset.is_none() {
            self.previous_theme_preset = Some(previous);
        }
        self.begin_target(SettingsSaveTarget::ThemePreset);
    }

    pub fn begin_max_log_files(&mut self, previous: usize) {
        if self.previous_max_log_files.is_none() {
            self.previous_max_log_files = Some(previous);
        }
        self.begin_target(SettingsSaveTarget::MaxLogFiles);
    }

    pub fn begin_custom_kubeconfig_paths(&mut self, previous: Vec<String>) {
        if self.previous_custom_kubeconfig_paths.is_none() {
            self.previous_custom_kubeconfig_paths = Some(previous);
        }
        self.begin_target(SettingsSaveTarget::CustomKubeconfigPaths);
    }

    pub fn begin_auto_check_updates(&mut self, previous: bool) {
        if self.previous_auto_check_updates.is_none() {
            self.previous_auto_check_updates = Some(previous);
        }
        self.begin_target(SettingsSaveTarget::AutoCheckUpdates);
    }

    pub fn begin_launch_on_startup(&mut self, previous: bool) {
        if self.previous_launch_on_startup.is_none() {
            self.previous_launch_on_startup = Some(previous);
        }
        self.begin_target(SettingsSaveTarget::LaunchOnStartup);
    }

    pub fn begin_close_to_tray(&mut self, previous: bool) {
        if self.previous_close_to_tray.is_none() {
            self.previous_close_to_tray = Some(previous);
        }
        self.begin_target(SettingsSaveTarget::CloseToTray);
    }

    pub fn begin_default_terminal_shell(&mut self, previous: String) {
        if self.previous_default_terminal_shell.is_none() {
            self.previous_default_terminal_shell = Some(previous);
        }
        self.begin_target(SettingsSaveTarget::DefaultTerminalShell);
    }

    pub fn begin_mono_font_family(&mut self, previous: String) {
        if self.previous_mono_font_family.is_none() {
            self.previous_mono_font_family = Some(previous);
        }
        self.begin_target(SettingsSaveTarget::MonoFontFamily);
    }

    pub fn begin_notification_preferences(&mut self, previous: NotificationPreferences) {
        if self.previous_notification_preferences.is_none() {
            self.previous_notification_preferences = Some(previous);
        }
        self.begin_target(SettingsSaveTarget::NotificationPreferences);
    }

    pub fn begin_proxy_settings(&mut self, previous: ProxySettings) {
        if self.previous_proxy_settings.is_none() {
            self.previous_proxy_settings = Some(previous);
        }
        self.begin_target(SettingsSaveTarget::ProxySettings);
    }

    pub fn begin_keyboard_shortcuts(&mut self, previous: HashMap<String, String>) {
        if self.previous_keyboard_shortcuts.is_none() {
            self.previous_keyboard_shortcuts = Some(previous);
        }
        self.begin_target(SettingsSaveTarget::KeyboardShortcuts);
    }

    pub fn begin_glass_preferences(&mut self, previous: GlassPreferences) {
        if self.previous_glass_preferences.is_none() {
            self.previous_glass_preferences = Some(previous);
        }
        self.begin_target(SettingsSaveTarget::GlassPreferences);
    }

    pub fn begin_motion_preferences(&mut self, previous: MotionPreferences) {
        if self.previous_motion_preferences.is_none() {
            self.previous_motion_preferences = Some(previous);
        }
        self.begin_target(SettingsSaveTarget::MotionPreferences);
    }

    pub fn begin_target(&mut self, target: SettingsSaveTarget) {
        *self.pending_counts.entry(target).or_insert(0) += 1;
    }

    fn settle_target(&mut self, target: SettingsSaveTarget) -> bool {
        let Some(count) = self.pending_counts.get_mut(&target) else {
            return true;
        };
        if *count > 1 {
            *count -= 1;
            false
        } else {
            self.pending_counts.remove(&target);
            true
        }
    }

    pub fn confirm(&mut self, target: SettingsSaveTarget) {
        if self.settle_target(target) {
            match target {
                SettingsSaveTarget::ThemePreset => self.previous_theme_preset = None,
                SettingsSaveTarget::ThemeMode => {}
                SettingsSaveTarget::MaxLogFiles => self.previous_max_log_files = None,
                SettingsSaveTarget::CustomKubeconfigPaths => {
                    self.previous_custom_kubeconfig_paths = None;
                }
                SettingsSaveTarget::AutoCheckUpdates => self.previous_auto_check_updates = None,
                SettingsSaveTarget::LaunchOnStartup => self.previous_launch_on_startup = None,
                SettingsSaveTarget::CloseToTray => self.previous_close_to_tray = None,
                SettingsSaveTarget::DefaultTerminalShell => {
                    self.previous_default_terminal_shell = None;
                }
                SettingsSaveTarget::MonoFontFamily => {
                    self.previous_mono_font_family = None;
                }
                SettingsSaveTarget::NotificationPreferences => {
                    self.previous_notification_preferences = None;
                }
                SettingsSaveTarget::ProxySettings => self.previous_proxy_settings = None,
                SettingsSaveTarget::KeyboardShortcuts => self.previous_keyboard_shortcuts = None,
                SettingsSaveTarget::GlassPreferences => self.previous_glass_preferences = None,
                SettingsSaveTarget::MotionPreferences => self.previous_motion_preferences = None,
                SettingsSaveTarget::ClusterCustomization
                | SettingsSaveTarget::TableConfig
                | SettingsSaveTarget::ClusterTableFilters => {}
            }
        }
    }

    pub fn rollback_theme_preset(&mut self) -> Option<ThemePreset> {
        if self.settle_target(SettingsSaveTarget::ThemePreset) {
            self.previous_theme_preset.take()
        } else {
            None
        }
    }

    pub fn rollback_max_log_files(&mut self) -> Option<usize> {
        if self.settle_target(SettingsSaveTarget::MaxLogFiles) {
            self.previous_max_log_files.take()
        } else {
            None
        }
    }

    pub fn rollback_custom_kubeconfig_paths(&mut self) -> Option<Vec<String>> {
        if self.settle_target(SettingsSaveTarget::CustomKubeconfigPaths) {
            self.previous_custom_kubeconfig_paths.take()
        } else {
            None
        }
    }

    pub fn rollback_auto_check_updates(&mut self) -> Option<bool> {
        if self.settle_target(SettingsSaveTarget::AutoCheckUpdates) {
            self.previous_auto_check_updates.take()
        } else {
            None
        }
    }

    pub fn rollback_launch_on_startup(&mut self) -> Option<bool> {
        if self.settle_target(SettingsSaveTarget::LaunchOnStartup) {
            self.previous_launch_on_startup.take()
        } else {
            None
        }
    }

    pub fn rollback_close_to_tray(&mut self) -> Option<bool> {
        if self.settle_target(SettingsSaveTarget::CloseToTray) {
            self.previous_close_to_tray.take()
        } else {
            None
        }
    }

    pub fn rollback_default_terminal_shell(&mut self) -> Option<String> {
        if self.settle_target(SettingsSaveTarget::DefaultTerminalShell) {
            self.previous_default_terminal_shell.take()
        } else {
            None
        }
    }

    pub fn rollback_mono_font_family(&mut self) -> Option<String> {
        if self.settle_target(SettingsSaveTarget::MonoFontFamily) {
            self.previous_mono_font_family.take()
        } else {
            None
        }
    }

    pub fn rollback_notification_preferences(&mut self) -> Option<NotificationPreferences> {
        if self.settle_target(SettingsSaveTarget::NotificationPreferences) {
            self.previous_notification_preferences.take()
        } else {
            None
        }
    }

    pub fn rollback_proxy_settings(&mut self) -> Option<ProxySettings> {
        if self.settle_target(SettingsSaveTarget::ProxySettings) {
            self.previous_proxy_settings.take()
        } else {
            None
        }
    }

    pub fn rollback_keyboard_shortcuts(&mut self) -> Option<HashMap<String, String>> {
        if self.settle_target(SettingsSaveTarget::KeyboardShortcuts) {
            self.previous_keyboard_shortcuts.take()
        } else {
            None
        }
    }

    pub fn rollback_glass_preferences(&mut self) -> Option<GlassPreferences> {
        if self.settle_target(SettingsSaveTarget::GlassPreferences) {
            self.previous_glass_preferences.take()
        } else {
            None
        }
    }

    pub fn rollback_motion_preferences(&mut self) -> Option<MotionPreferences> {
        if self.settle_target(SettingsSaveTarget::MotionPreferences) {
            self.previous_motion_preferences.take()
        } else {
            None
        }
    }

    pub fn rollback_target(&mut self, target: SettingsSaveTarget) {
        let _ = self.settle_target(target);
    }

    #[cfg(test)]
    pub fn is_pending(&self, target: SettingsSaveTarget) -> bool {
        self.pending_counts.contains_key(&target)
    }

    pub fn has_any_pending(&self) -> bool {
        !self.pending_counts.is_empty()
    }

    #[cfg(test)]
    pub fn clear(&mut self) {
        self.previous_theme_preset = None;
        self.previous_max_log_files = None;
        self.previous_custom_kubeconfig_paths = None;
        self.previous_auto_check_updates = None;
        self.previous_launch_on_startup = None;
        self.previous_close_to_tray = None;
        self.previous_default_terminal_shell = None;
        self.previous_mono_font_family = None;
        self.previous_notification_preferences = None;
        self.previous_proxy_settings = None;
        self.previous_keyboard_shortcuts = None;
        self.pending_counts.clear();
    }
}

#[cfg(test)]
#[path = "../tests/optimistic.rs"]
mod tests;
