use std::collections::VecDeque;

use gpui::ElementId;
use gpui::component::notification::{Notification, NotificationType};
use orbit_core::config::NotificationPreferences;

/// Marker type used to namespace Orbit action toast notifications in `gpui-kit`'s `NotificationList`.
pub struct OrbitActionToast;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionToastKind {
    Success,
    Error,
    Warning,
    Info,
}

impl ActionToastKind {
    pub fn to_notification_type(self) -> NotificationType {
        match self {
            Self::Success => NotificationType::Success,
            Self::Error => NotificationType::Error,
            Self::Warning => NotificationType::Warning,
            Self::Info => NotificationType::Info,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionToast {
    pub id: u64,
    pub kind: ActionToastKind,
    pub title: String,
    pub message: String,
}

impl ActionToast {
    pub fn to_notification(&self) -> Notification {
        Notification::new()
            .id1::<OrbitActionToast>(ElementId::NamedInteger(
                "orbit-action-toast".into(),
                self.id,
            ))
            .with_type(self.kind.to_notification_type())
            .title(self.title.clone())
            .message(self.message.clone())
            .autohide(true)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActionToastState {
    pending: VecDeque<ActionToast>,
    last_pushed: Option<ActionToast>,
    clear_requested: bool,
    next_id: u64,
    preferences: NotificationPreferences,
}

impl ActionToastState {
    pub fn set_notification_preferences(&mut self, preferences: NotificationPreferences) {
        self.preferences = preferences;
    }

    pub fn show_success(&mut self, title: impl Into<String>, message: impl Into<String>) -> u64 {
        self.push(ActionToastKind::Success, title, message)
    }

    pub fn show_error(&mut self, title: impl Into<String>, message: impl Into<String>) -> u64 {
        self.push(ActionToastKind::Error, title, message)
    }

    pub fn show_warning(&mut self, title: impl Into<String>, message: impl Into<String>) -> u64 {
        self.push(ActionToastKind::Warning, title, message)
    }

    pub fn show_info(&mut self, title: impl Into<String>, message: impl Into<String>) -> u64 {
        self.push(ActionToastKind::Info, title, message)
    }

    fn should_emit(&self, kind: ActionToastKind) -> bool {
        if !self.preferences.enable_toasts {
            return false;
        }
        match kind {
            ActionToastKind::Success => self.preferences.notify_on_success,
            ActionToastKind::Error => self.preferences.notify_on_error,
            ActionToastKind::Warning | ActionToastKind::Info => true,
        }
    }

    fn push(
        &mut self,
        kind: ActionToastKind,
        title: impl Into<String>,
        message: impl Into<String>,
    ) -> u64 {
        if !self.should_emit(kind) {
            return 0;
        }
        self.next_id = self.next_id.saturating_add(1);
        let id = self.next_id;
        let toast = ActionToast {
            id,
            kind,
            title: title.into(),
            message: message.into(),
        };
        self.last_pushed = Some(toast.clone());
        self.pending.push_back(toast);
        id
    }

    pub fn drain_pending(&mut self) -> std::collections::vec_deque::Drain<'_, ActionToast> {
        self.pending.drain(..)
    }

    pub fn take_clear_requested(&mut self) -> bool {
        std::mem::take(&mut self.clear_requested)
    }

    pub fn dismiss(&mut self) {
        self.pending.clear();
        self.last_pushed = None;
        self.clear_requested = true;
    }

    pub fn reset_for_disconnect(&mut self) {
        self.dismiss();
    }

    pub fn current(&self) -> Option<&ActionToast> {
        self.last_pushed.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::component::notification::NotificationType;

    #[test]
    fn test_action_toast_enqueues_all_severities_and_drains_fifo() {
        let mut state = ActionToastState::default();
        assert!(state.current().is_none());

        let id1 = state.show_success("Scaled", "Scaled web to 3 replicas.");
        let id2 = state.show_error("Failed", "Permission denied.");
        let id3 = state.show_warning("Degraded", "Pod restarted.");
        let id4 = state.show_info("Copied", "Copied URL to clipboard.");

        assert!(id1 < id2 && id2 < id3 && id3 < id4);
        assert_eq!(state.current().map(|t| t.id), Some(id4));

        let drained: Vec<ActionToast> = state.drain_pending().collect();
        assert_eq!(drained.len(), 4);
        assert_eq!(drained[0].id, id1);
        assert!(matches!(
            drained[0].kind.to_notification_type(),
            NotificationType::Success
        ));
        assert_eq!(drained[1].id, id2);
        assert!(matches!(
            drained[1].kind.to_notification_type(),
            NotificationType::Error
        ));
        assert_eq!(drained[2].id, id3);
        assert!(matches!(
            drained[2].kind.to_notification_type(),
            NotificationType::Warning
        ));
        assert_eq!(drained[3].id, id4);
        assert!(matches!(
            drained[3].kind.to_notification_type(),
            NotificationType::Info
        ));

        assert_eq!(state.drain_pending().count(), 0);
        assert_eq!(state.current().map(|t| t.id), Some(id4));
    }

    #[test]
    fn test_action_toast_reset_for_disconnect_clears_pending_and_sets_clear_flag() {
        let mut state = ActionToastState::default();
        state.show_success("Scaled", "Scaled web to 3 replicas.");
        assert!(!state.take_clear_requested());

        state.reset_for_disconnect();
        assert!(state.current().is_none());
        assert_eq!(state.drain_pending().count(), 0);
        assert!(state.take_clear_requested());
        assert!(!state.take_clear_requested());
    }

    #[test]
    fn test_action_toast_to_notification_builds_autohide_notification() {
        let kinds = [
            ActionToastKind::Success,
            ActionToastKind::Error,
            ActionToastKind::Warning,
            ActionToastKind::Info,
        ];
        for (idx, kind) in kinds.into_iter().enumerate() {
            let toast = ActionToast {
                id: (idx + 1) as u64,
                kind,
                title: format!("Title {idx}"),
                message: format!("Message {idx}"),
            };
            let _notification = toast.to_notification();
        }
    }

    #[test]
    fn test_action_toast_respects_notification_preferences() {
        let mut state = ActionToastState::default();

        // Disable all toasts
        state.set_notification_preferences(NotificationPreferences {
            enable_toasts: false,
            notify_on_success: true,
            notify_on_error: true,
            notify_on_updates: true,
        });
        assert_eq!(state.show_success("Ok", "Done"), 0);
        assert_eq!(state.show_error("Err", "Boom"), 0);
        assert_eq!(state.drain_pending().count(), 0);

        // Enable toasts, disable success only
        state.set_notification_preferences(NotificationPreferences {
            enable_toasts: true,
            notify_on_success: false,
            notify_on_error: true,
            notify_on_updates: true,
        });
        assert_eq!(state.show_success("Ok", "Suppressed"), 0);
        assert!(state.show_error("Err", "Shown") > 0);
        assert_eq!(state.drain_pending().count(), 1);

        // Enable toasts, disable error only
        state.set_notification_preferences(NotificationPreferences {
            enable_toasts: true,
            notify_on_success: true,
            notify_on_error: false,
            notify_on_updates: true,
        });
        assert_eq!(state.show_error("Err", "Suppressed"), 0);
        assert!(state.show_success("Ok", "Shown") > 0);
        assert_eq!(state.drain_pending().count(), 1);
    }
}
