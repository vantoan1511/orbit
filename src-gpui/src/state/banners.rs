use std::collections::HashSet;

use gpui::component::alert::AlertVariant;
use orbit_core::config::OrbitConfig;
use orbit_core::migration::MigrationMarker;
use orbit_core::updater::StagedUpdate;

pub const KUBECONFIG_ERROR_BANNER_ID: &str = "kubeconfig-error";
pub const NATIVE_MIGRATION_WELCOME_ID: &str = "native-1.0.0-migration-welcome";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DisconnectedWelcomeTab {
    MigrationWelcome,
    #[default]
    Clusters,
}

#[derive(Debug, Clone, Default)]
pub struct MigrationWelcomeState {
    marker: Option<MigrationMarker>,
    open: bool,
    dismissed: bool,
    disconnected_tab: DisconnectedWelcomeTab,
}

impl MigrationWelcomeState {
    pub fn from_startup(marker: Option<MigrationMarker>, config: &OrbitConfig) -> Self {
        let dismissed = config.is_banner_dismissed(NATIVE_MIGRATION_WELCOME_ID);
        let has_activity = marker
            .as_ref()
            .is_some_and(MigrationMarker::has_legacy_migration_activity);
        let open = has_activity && !dismissed;
        let disconnected_tab = if open {
            DisconnectedWelcomeTab::MigrationWelcome
        } else {
            DisconnectedWelcomeTab::Clusters
        };
        Self {
            marker,
            open,
            dismissed,
            disconnected_tab,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    #[cfg(test)]
    pub fn is_dismissed(&self) -> bool {
        self.dismissed
    }

    pub fn marker(&self) -> Option<&MigrationMarker> {
        self.marker.as_ref()
    }

    pub fn disconnected_tab(&self) -> DisconnectedWelcomeTab {
        self.disconnected_tab
    }

    pub fn select_disconnected_tab(&mut self, tab: DisconnectedWelcomeTab) {
        if self.open {
            self.disconnected_tab = tab;
        }
    }

    /// Marks closed & dismissed. Returns `Some(NATIVE_MIGRATION_WELCOME_ID)` on first dismissal
    /// (idempotent — returns `None` if already dismissed).
    pub fn dismiss(&mut self) -> Option<String> {
        self.open = false;
        self.disconnected_tab = DisconnectedWelcomeTab::Clusters;
        if self.dismissed {
            return None;
        }
        self.dismissed = true;
        Some(NATIVE_MIGRATION_WELCOME_ID.to_string())
    }
}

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
#[allow(dead_code)]
pub enum BannerPersistence {
    SessionOnly,
    Persisted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceBanner {
    pub id: String,
    pub variant: WorkspaceBannerVariant,
    pub message: String,
    pub closable: bool,
    pub persistence: BannerPersistence,
}

/// Tracks the verified, staged app update and whether it is currently being applied.
#[derive(Debug, Clone, Default)]
pub struct AppUpdateState {
    staged: Option<StagedUpdate>,
    applying: bool,
}

impl AppUpdateState {
    pub fn set_staged(&mut self, staged: StagedUpdate) {
        self.staged = Some(staged);
    }

    pub fn staged_version(&self) -> Option<&str> {
        self.staged.as_ref().map(|s| s.version.as_str())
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
    /// so `staged` is cleared to prevent retrying on a consumed file.
    pub fn apply_failed(&mut self, binary_replaced: bool) {
        self.applying = false;
        if binary_replaced {
            self.staged = None;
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
    }
}

#[cfg(test)]
#[path = "../tests/banners.rs"]
mod tests;
