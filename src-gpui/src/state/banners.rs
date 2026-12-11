use std::collections::HashSet;

use gpui::component::alert::AlertVariant;
use orbit_core::releases::ReleaseUpdateInfo;
use orbit_core::updater::StagedUpdate;

pub const KUBECONFIG_ERROR_BANNER_ID: &str = "kubeconfig-error";
const APP_UPDATE_BANNER_PREFIX: &str = "app-update-";
const APP_UPDATE_READY_BANNER_PREFIX: &str = "app-update-ready-";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum WorkspaceBannerVariant {
    Info,
    Success,
    Warning,
    Error,
}

impl WorkspaceBannerVariant {
    pub fn to_alert_variant(self) -> AlertVariant {
        match self {
            Self::Info => AlertVariant::Info,
            Self::Success => AlertVariant::Success,
            Self::Warning => AlertVariant::Warning,
            Self::Error => AlertVariant::Error,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BannerPersistence {
    SessionOnly,
    Persisted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkspaceBannerAction {
    RestartToUpdate,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceBanner {
    pub id: String,
    pub variant: WorkspaceBannerVariant,
    pub message: String,
    pub closable: bool,
    pub persistence: BannerPersistence,
    pub action: Option<WorkspaceBannerAction>,
}

/// Tracks the discovered and staged app update and whether it is currently being applied.
#[derive(Debug, Clone, Default)]
pub struct AppUpdateState {
    available: Option<ReleaseUpdateInfo>,
    staged: Option<StagedUpdate>,
    applying: bool,
}

impl AppUpdateState {
    pub fn set_available(&mut self, info: ReleaseUpdateInfo) {
        self.available = Some(info);
    }

    pub fn set_staged(&mut self, staged: StagedUpdate) {
        self.staged = Some(staged);
    }

    pub fn is_applying(&self) -> bool {
        self.applying
    }

    /// Starts applying the staged update; `None` if nothing is staged or an apply is in flight.
    pub fn begin_apply(&mut self) -> Option<StagedUpdate> {
        if self.applying {
            return None;
        }
        let staged = self.staged.clone()?;
        self.applying = true;
        Some(staged)
    }

    /// Resets in-flight state after an apply failure.
    /// When `binary_replaced` is true, the staged artifact was already moved onto the executable,
    /// so `staged` is cleared and `None` is returned. Otherwise returns the available release info
    /// so the UI can restore the "Update available" banner.
    pub fn apply_failed(&mut self, binary_replaced: bool) -> Option<ReleaseUpdateInfo> {
        self.applying = false;
        if binary_replaced {
            self.staged = None;
            None
        } else {
            self.available.clone()
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct WorkspaceBannerState {
    banners: Vec<WorkspaceBanner>,
    session_dismissed: HashSet<String>,
    persisted_dismissed: HashSet<String>,
}

impl WorkspaceBannerState {
    pub fn from_persisted(ids: impl IntoIterator<Item = String>) -> Self {
        let persisted_dismissed = ids
            .into_iter()
            .map(|id| id.trim().to_string())
            .filter(|id| !id.is_empty())
            .collect();
        Self {
            banners: Vec::new(),
            session_dismissed: HashSet::new(),
            persisted_dismissed,
        }
    }

    pub fn upsert(&mut self, banner: WorkspaceBanner) {
        if let Some(existing) = self.banners.iter_mut().find(|b| b.id == banner.id) {
            *existing = banner;
        } else {
            self.banners.push(banner);
        }
    }

    pub fn remove(&mut self, id: &str) {
        self.banners.retain(|b| b.id != id);
    }

    /// Upserts the "update available" banner unless an "update ready" banner is already active.
    pub fn apply_update_available(&mut self, info: &ReleaseUpdateInfo) {
        if self
            .banners
            .iter()
            .any(|b| b.id.starts_with(APP_UPDATE_READY_BANNER_PREFIX))
        {
            return;
        }
        self.upsert(app_update_banner(info));
    }

    /// Replaces any "update available" banner with the "update ready" banner for `staged`.
    pub fn apply_update_ready(&mut self, staged: &StagedUpdate) {
        self.banners
            .retain(|b| !b.id.starts_with(APP_UPDATE_BANNER_PREFIX));
        self.upsert(app_update_ready_banner(staged));
    }

    /// Clears the "update ready" banner after an apply failure and restores the "update available"
    /// banner when `available` is present.
    pub fn apply_update_failed(&mut self, available: Option<&ReleaseUpdateInfo>) {
        self.banners
            .retain(|b| !b.id.starts_with(APP_UPDATE_BANNER_PREFIX));
        if let Some(info) = available {
            self.upsert(app_update_banner(info));
        }
    }

    pub fn reset_session_dismissal(&mut self, id: &str) {
        self.session_dismissed.remove(id);
    }

    /// Marks banner dismissed; returns `Some(banner_id)` if `BannerPersistence::Persisted`.
    pub fn dismiss(&mut self, id: &str) -> Option<String> {
        let persistence = self
            .banners
            .iter()
            .find(|b| b.id == id)
            .map(|b| b.persistence)
            .unwrap_or(BannerPersistence::SessionOnly);

        match persistence {
            BannerPersistence::Persisted => {
                self.persisted_dismissed.insert(id.to_string());
                Some(id.to_string())
            }
            BannerPersistence::SessionOnly => {
                self.session_dismissed.insert(id.to_string());
                None
            }
        }
    }

    pub fn is_dismissed(&self, id: &str) -> bool {
        self.session_dismissed.contains(id) || self.persisted_dismissed.contains(id)
    }

    pub fn visible_banners(&self) -> Vec<&WorkspaceBanner> {
        self.banners
            .iter()
            .filter(|b| !self.is_dismissed(&b.id))
            .collect()
    }
}

pub fn kubeconfig_error_banner(message: impl Into<String>) -> WorkspaceBanner {
    WorkspaceBanner {
        id: KUBECONFIG_ERROR_BANNER_ID.to_string(),
        variant: WorkspaceBannerVariant::Error,
        message: message.into(),
        closable: true,
        persistence: BannerPersistence::SessionOnly,
        action: None,
    }
}

pub fn app_update_banner(info: &ReleaseUpdateInfo) -> WorkspaceBanner {
    let label = info
        .title
        .as_deref()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or(&info.tag_name);
    WorkspaceBanner {
        id: format!("{APP_UPDATE_BANNER_PREFIX}{}", info.tag_name),
        variant: WorkspaceBannerVariant::Info,
        message: format!("Update available: {label} ({})", info.html_url),
        closable: true,
        persistence: BannerPersistence::Persisted,
        action: None,
    }
}

pub fn app_update_ready_banner(staged: &StagedUpdate) -> WorkspaceBanner {
    WorkspaceBanner {
        id: format!("{APP_UPDATE_READY_BANNER_PREFIX}v{}", staged.version),
        variant: WorkspaceBannerVariant::Info,
        message: format!("Update ready: v{}", staged.version),
        closable: true,
        persistence: BannerPersistence::SessionOnly,
        action: Some(WorkspaceBannerAction::RestartToUpdate),
    }
}

#[cfg(test)]
#[path = "../tests/banners.rs"]
mod tests;
