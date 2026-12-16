use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SafeModeUnlockPreset {
    M5,
    M15,
    M30,
}

impl SafeModeUnlockPreset {
    pub const ALL: [Self; 3] = [Self::M5, Self::M15, Self::M30];

    pub fn duration(self) -> Duration {
        match self {
            Self::M5 => Duration::from_secs(5 * 60),
            Self::M15 => Duration::from_secs(15 * 60),
            Self::M30 => Duration::from_secs(30 * 60),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::M5 => "5 min",
            Self::M15 => "15 min",
            Self::M30 => "30 min",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SafeModeUnlockSession {
    pub cluster_id: String,
    pub expires_at: Instant,
    pub generation: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SafeModeUnlockModalState {
    pub cluster_id: String,
    pub cluster_name: String,
    pub blocked_action: Option<String>,
    pub selected_preset: SafeModeUnlockPreset,
}

#[derive(Debug, Clone, Default)]
pub struct SafeModeState {
    pub active_unlock: Option<SafeModeUnlockSession>,
    pub modal: Option<SafeModeUnlockModalState>,
    next_generation: u64,
}

impl SafeModeState {
    pub fn is_write_locked(&self, cluster_id: &str, cluster_safe_mode: bool, now: Instant) -> bool {
        if !cluster_safe_mode {
            return false;
        }
        self.remaining_unlock(cluster_id, now).is_none()
    }

    pub fn remaining_unlock(&self, cluster_id: &str, now: Instant) -> Option<Duration> {
        let session = self.active_unlock.as_ref()?;
        if session.cluster_id != cluster_id || now >= session.expires_at {
            return None;
        }
        Some(session.expires_at.saturating_duration_since(now))
    }

    pub fn format_remaining(duration: Duration) -> String {
        let total_secs = if duration.is_zero() {
            0
        } else {
            duration.as_secs() + u64::from(duration.subsec_nanos() > 0)
        };
        let mins = total_secs / 60;
        let secs = total_secs % 60;
        format!("{mins:02}:{secs:02}")
    }

    pub fn open_modal(
        &mut self,
        cluster_id: String,
        cluster_name: String,
        blocked_action: Option<String>,
    ) {
        self.modal = Some(SafeModeUnlockModalState {
            cluster_id,
            cluster_name,
            blocked_action,
            selected_preset: SafeModeUnlockPreset::M5,
        });
    }

    pub fn close_modal(&mut self) {
        self.modal = None;
    }

    pub fn select_preset(&mut self, preset: SafeModeUnlockPreset) {
        if let Some(modal) = self.modal.as_mut() {
            modal.selected_preset = preset;
        }
    }

    pub fn unlock(
        &mut self,
        cluster_id: String,
        preset: SafeModeUnlockPreset,
        now: Instant,
    ) -> u64 {
        self.next_generation = self.next_generation.wrapping_add(1).max(1);
        let generation = self.next_generation;
        self.active_unlock = Some(SafeModeUnlockSession {
            cluster_id,
            expires_at: now + preset.duration(),
            generation,
        });
        self.modal = None;
        generation
    }

    pub fn lock(&mut self) -> bool {
        self.active_unlock.take().is_some()
    }

    pub fn lock_cluster(&mut self, cluster_id: &str) -> bool {
        let was_unlocked = if self
            .active_unlock
            .as_ref()
            .is_some_and(|session| session.cluster_id == cluster_id)
        {
            self.active_unlock = None;
            true
        } else {
            false
        };
        if self
            .modal
            .as_ref()
            .is_some_and(|modal| modal.cluster_id == cluster_id)
        {
            self.modal = None;
        }
        was_unlocked
    }

    pub fn expire_if_needed(&mut self, now: Instant) -> Option<String> {
        let expired = self
            .active_unlock
            .as_ref()
            .is_some_and(|session| now >= session.expires_at);
        if expired {
            self.active_unlock.take().map(|session| session.cluster_id)
        } else {
            None
        }
    }

    pub fn on_cluster_changed(&mut self, next_cluster_id: Option<&str>) {
        if self
            .active_unlock
            .as_ref()
            .is_some_and(|session| Some(session.cluster_id.as_str()) != next_cluster_id)
        {
            self.active_unlock = None;
        }
        if self
            .modal
            .as_ref()
            .is_some_and(|modal| Some(modal.cluster_id.as_str()) != next_cluster_id)
        {
            self.modal = None;
        }
    }
}

#[cfg(test)]
#[path = "../tests/safe_mode.rs"]
mod tests;

pub fn format_titlebar_safe_mode_label(remaining: Option<Duration>) -> String {
    match remaining {
        Some(rem) => format!("PROD · {}", SafeModeState::format_remaining(rem)),
        None => "PROD · Safe Mode".to_string(),
    }
}

pub fn format_sidebar_safe_mode_subtitle(remaining: Option<Duration>) -> String {
    match remaining {
        Some(rem) => format!("Unlocked · {}", SafeModeState::format_remaining(rem)),
        None => "Safe Mode".to_string(),
    }
}
