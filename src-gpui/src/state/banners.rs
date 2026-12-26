use std::collections::HashSet;

use gpui::component::alert::AlertVariant;
use orbit_core::config::OrbitConfig;
use orbit_core::migration::MigrationMarker;
use orbit_core::updater::StagedUpdate;

pub const KUBECONFIG_ERROR_BANNER_ID: &str = "kubeconfig-error";
pub const ACTIVE_CONTEXT_REMOVED_BANNER_ID: &str = "active-context-removed";
pub const NATIVE_MIGRATION_WELCOME_ID: &str = "native-1.0.0-migration-welcome";

#[derive(Debug, Clone, Default)]
pub struct MigrationWelcomeState {
    marker: Option<MigrationMarker>,
    open: bool,
    dismissed: bool,
}

impl MigrationWelcomeState {
    pub fn from_startup(marker: Option<MigrationMarker>, config: &OrbitConfig) -> Self {
        let dismissed = config.is_banner_dismissed(NATIVE_MIGRATION_WELCOME_ID);
        let has_activity = marker
            .as_ref()
            .is_some_and(MigrationMarker::has_legacy_migration_activity);
        let open = has_activity && !dismissed;
        Self {
            marker,
            open,
            dismissed,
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

    /// Marks closed & dismissed. Returns `Some(NATIVE_MIGRATION_WELCOME_ID)` on first dismissal
    /// (idempotent — returns `None` if already dismissed).
    pub fn dismiss(&mut self) -> Option<String> {
        self.open = false;
        if self.dismissed {
            return None;
        }
        self.dismissed = true;
        Some(NATIVE_MIGRATION_WELCOME_ID.to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum WhatsNewLoadStatus {
    #[default]
    Idle,
    Loading,
    Loaded(String),
    Unavailable,
}

#[derive(Debug, Clone, Default)]
pub struct WhatsNewState {
    current_version: String,
    previous_version: Option<String>,
    open: bool,
    recorded_seen: bool,
    status: WhatsNewLoadStatus,
    request_seq: u64,
}

impl WhatsNewState {
    /// Evaluates startup state for the "What's New" release notes tab.
    ///
    /// Returns `(state, silent_persist_version)`. Fresh installs and 1.0.0 migration welcome
    /// sessions silently record `current_version` without opening a competing tab.
    pub fn from_startup(
        current_version: &str,
        config: &OrbitConfig,
        migration_welcome_open: bool,
    ) -> (Self, Option<String>) {
        let current = current_version.trim().trim_start_matches('v').to_string();
        let last_seen = config
            .last_seen_version()
            .map(|v| v.trim().trim_start_matches('v').to_string())
            .filter(|v| !v.is_empty());

        match last_seen {
            None => (
                Self {
                    current_version: current.clone(),
                    previous_version: None,
                    open: false,
                    recorded_seen: true,
                    status: WhatsNewLoadStatus::Idle,
                    request_seq: 0,
                },
                if current.is_empty() {
                    None
                } else {
                    Some(current)
                },
            ),
            Some(prev) if prev == current => (
                Self {
                    current_version: current,
                    previous_version: None,
                    open: false,
                    recorded_seen: true,
                    status: WhatsNewLoadStatus::Idle,
                    request_seq: 0,
                },
                None,
            ),
            Some(prev) if migration_welcome_open => (
                Self {
                    current_version: current.clone(),
                    previous_version: Some(prev),
                    open: false,
                    recorded_seen: true,
                    status: WhatsNewLoadStatus::Idle,
                    request_seq: 0,
                },
                if current.is_empty() {
                    None
                } else {
                    Some(current)
                },
            ),
            Some(prev) => (
                Self {
                    current_version: current,
                    previous_version: Some(prev),
                    open: true,
                    recorded_seen: false,
                    status: WhatsNewLoadStatus::Loading,
                    request_seq: 1,
                },
                None,
            ),
        }
    }

    pub fn current_version(&self) -> &str {
        &self.current_version
    }

    pub fn previous_version(&self) -> Option<&str> {
        self.previous_version.as_deref()
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn status(&self) -> &WhatsNewLoadStatus {
        &self.status
    }

    pub fn request_seq(&self) -> u64 {
        self.request_seq
    }

    /// Applies a release notes response if `request_seq` matches the latest in-flight request.
    pub fn apply_loaded(&mut self, request_seq: u64, notes: Option<String>) -> bool {
        if request_seq != self.request_seq {
            return false;
        }
        let cleaned = notes
            .map(|body| body.trim().to_string())
            .filter(|body| !body.is_empty());
        self.status = match cleaned {
            Some(body) => WhatsNewLoadStatus::Loaded(body),
            None => WhatsNewLoadStatus::Unavailable,
        };
        true
    }

    /// Marks the tab closed. Returns `Some(current_version)` once on first dismissal so the caller
    /// can persist `lastSeenVersion`, then returns `None` on subsequent calls.
    pub fn dismiss(&mut self) -> Option<String> {
        self.open = false;
        if self.recorded_seen || self.current_version.is_empty() {
            return None;
        }
        self.recorded_seen = true;
        Some(self.current_version.clone())
    }

    /// Opens the What's New tab on demand (e.g. from Settings → About & Updates).
    /// Returns `Some(request_seq)` when a network fetch should be triggered, or `None` if notes
    /// are already loaded.
    pub fn open_manual(&mut self) -> Option<u64> {
        self.open = true;
        if matches!(self.status, WhatsNewLoadStatus::Loaded(_)) {
            return None;
        }
        Some(self.retry_load())
    }

    /// Transitions to `Loading`, increments `request_seq`, and returns the new sequence number.
    pub fn retry_load(&mut self) -> u64 {
        self.request_seq = self.request_seq.saturating_add(1);
        self.status = WhatsNewLoadStatus::Loading;
        self.request_seq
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

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum AppUpdateCheckStatus {
    #[default]
    Idle,
    Checking,
    Downloading(String),
    UpToDate,
    Failed(String),
}

/// Tracks the verified, staged app update, check lifecycle, and whether it is currently being applied.
#[derive(Debug, Clone, Default)]
pub struct AppUpdateState {
    staged: Option<StagedUpdate>,
    applying: bool,
    check_status: AppUpdateCheckStatus,
}

impl AppUpdateState {
    pub fn check_status(&self) -> &AppUpdateCheckStatus {
        &self.check_status
    }

    pub fn is_checking(&self) -> bool {
        matches!(
            self.check_status,
            AppUpdateCheckStatus::Checking | AppUpdateCheckStatus::Downloading(_)
        )
    }

    /// Transitions to `Checking` if no check, download, or apply is currently in flight.
    pub fn begin_check(&mut self) -> bool {
        if self.applying || self.is_checking() {
            return false;
        }
        self.check_status = AppUpdateCheckStatus::Checking;
        true
    }

    pub fn set_downloading(&mut self, version: String) {
        self.check_status = AppUpdateCheckStatus::Downloading(version);
    }

    pub fn set_up_to_date(&mut self) {
        self.check_status = AppUpdateCheckStatus::UpToDate;
    }

    pub fn set_check_failed(&mut self, message: String) {
        self.check_status = AppUpdateCheckStatus::Failed(message);
    }

    pub fn reset_check_status(&mut self) {
        self.check_status = AppUpdateCheckStatus::Idle;
    }

    pub fn set_staged(&mut self, staged: StagedUpdate) {
        self.staged = Some(staged);
        self.check_status = AppUpdateCheckStatus::Idle;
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

pub fn active_context_removed_banner(cluster_display_name: &str) -> WorkspaceBanner {
    WorkspaceBanner {
        id: ACTIVE_CONTEXT_REMOVED_BANNER_ID.to_string(),
        variant: WorkspaceBannerVariant::Warning,
        message: format!(
            "Active context \"{cluster_display_name}\" was removed from kubeconfig. Switch clusters or disconnect when ready."
        ),
        closable: true,
        persistence: BannerPersistence::SessionOnly,
    }
}

#[cfg(test)]
#[path = "../tests/banners.rs"]
mod tests;
