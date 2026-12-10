use std::collections::HashMap;

use orbit_core::kubernetes::models::ContainerImageInfo;

use crate::theme::ThemeMode;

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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingsSaveTarget {
    ThemeMode,
    ExperienceFeatures,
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
    entries: HashMap<OptimisticResourceKey, PendingMutationRecord>,
}

impl OptimisticMutationsState {
    /// Records an in-flight mutation. Preserves the first confirmed snapshot and tracks
    /// `in_flight` count across rapid consecutive mutations so intermediate settlements do not
    /// prematurely clear pending indicators or roll back over newer edits.
    fn begin(
        &mut self,
        key: OptimisticResourceKey,
        kind: PendingMutationKind,
        snapshot: OptimisticSnapshot,
    ) {
        self.entries
            .entry(key)
            .and_modify(|record| {
                record.entry.kind = kind;
                record.in_flight += 1;
            })
            .or_insert(PendingMutationRecord {
                entry: OptimisticMutationEntry { kind, snapshot },
                in_flight: 1,
            });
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

    fn settle(&mut self, key: &OptimisticResourceKey) -> Option<OptimisticMutationEntry> {
        let record = self.entries.get_mut(key)?;
        if record.in_flight > 1 {
            record.in_flight -= 1;
            return None;
        }
        self.entries.remove(key).map(|r| r.entry)
    }

    pub fn confirm(&mut self, key: &OptimisticResourceKey) -> Option<OptimisticMutationEntry> {
        self.settle(key)
    }

    pub fn rollback(&mut self, key: &OptimisticResourceKey) -> Option<OptimisticMutationEntry> {
        self.settle(key)
    }

    pub fn pending_for(&self, key: &OptimisticResourceKey) -> Option<&OptimisticMutationEntry> {
        self.entries.get(key).map(|r| &r.entry)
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
    previous_theme_mode: Option<ThemeMode>,
    previous_experience_features: Option<bool>,
    pending_counts: HashMap<SettingsSaveTarget, usize>,
}

impl OptimisticSettingsState {
    pub fn begin_theme_mode(&mut self, previous: ThemeMode) {
        if self.previous_theme_mode.is_none() {
            self.previous_theme_mode = Some(previous);
        }
        self.begin_target(SettingsSaveTarget::ThemeMode);
    }

    pub fn begin_experience_features(&mut self, previous: bool) {
        if self.previous_experience_features.is_none() {
            self.previous_experience_features = Some(previous);
        }
        self.begin_target(SettingsSaveTarget::ExperienceFeatures);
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
                SettingsSaveTarget::ThemeMode => self.previous_theme_mode = None,
                SettingsSaveTarget::ExperienceFeatures => self.previous_experience_features = None,
                SettingsSaveTarget::TableConfig | SettingsSaveTarget::ClusterTableFilters => {}
            }
        }
    }

    pub fn rollback_theme_mode(&mut self) -> Option<ThemeMode> {
        if self.settle_target(SettingsSaveTarget::ThemeMode) {
            self.previous_theme_mode.take()
        } else {
            None
        }
    }

    pub fn rollback_experience_features(&mut self) -> Option<bool> {
        if self.settle_target(SettingsSaveTarget::ExperienceFeatures) {
            self.previous_experience_features.take()
        } else {
            None
        }
    }

    pub fn rollback_target(&mut self, target: SettingsSaveTarget) {
        let _ = self.settle_target(target);
    }

    pub fn is_pending(&self, target: SettingsSaveTarget) -> bool {
        self.pending_counts.contains_key(&target)
    }

    #[cfg(test)]
    pub fn clear(&mut self) {
        self.previous_theme_mode = None;
        self.previous_experience_features = None;
        self.pending_counts.clear();
    }
}

#[cfg(test)]
#[path = "../tests/optimistic.rs"]
mod tests;
