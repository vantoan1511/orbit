use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use gpui::component::tab::{Tab, TabBar};
use gpui::{AnyElement, App, FontWeight, MouseButton, Styled, Window, div, prelude::*, px};
use lucide_icons::Icon;
use orbit_core::kubernetes::models::{ClusterInfo, UserProfileInfo};
use orbit_ui::{
    Badge, BadgeSize, Button, ButtonSize, ButtonVariant, CopyButton, DescriptionItem,
    DescriptionList, EmptyState, StatusTone, Tooltip,
};

use crate::icons::render_icon;
use crate::theme::{OrbitTheme, apply_text_step};

pub const SHELL_DRAWER_WIDTH: f32 = 420.0;
pub const MAX_NOTIFICATIONS: usize = 100;

pub type ShellDrawerVoidCallback = Rc<dyn Fn(&mut Window, &mut App)>;
pub type ShellDrawerFilterCallback = Rc<dyn Fn(NotificationFilterTab, &mut Window, &mut App)>;
pub type ShellDrawerIdCallback = Rc<dyn Fn(u64, &mut Window, &mut App)>;
pub type ShellDrawerTextCallback = Rc<dyn Fn(String, &mut Window, &mut App)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActiveShellDrawer {
    #[default]
    None,
    Notifications,
    UserProfile,
}

impl ActiveShellDrawer {
    pub fn toggle(&mut self, target: Self) {
        *self = if *self == target { Self::None } else { target };
    }

    pub fn close(&mut self) -> bool {
        if *self == Self::None {
            false
        } else {
            *self = Self::None;
            true
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationSeverity {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NotificationFilterTab {
    #[default]
    All,
    Unread,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationItem {
    pub id: u64,
    pub title: String,
    pub message: String,
    pub severity: NotificationSeverity,
    pub timestamp_secs: u64,
    pub read: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NotificationCenterState {
    pub items: Vec<NotificationItem>,
    pub filter: NotificationFilterTab,
    next_id: u64,
}

impl NotificationCenterState {
    pub fn push(
        &mut self,
        severity: NotificationSeverity,
        title: impl Into<String>,
        message: impl Into<String>,
        timestamp_secs: u64,
    ) -> u64 {
        self.next_id = self.next_id.saturating_add(1);
        let id = self.next_id;
        self.items.insert(
            0,
            NotificationItem {
                id,
                title: title.into(),
                message: message.into(),
                severity,
                timestamp_secs,
                read: false,
            },
        );
        if self.items.len() > MAX_NOTIFICATIONS {
            self.items.truncate(MAX_NOTIFICATIONS);
        }
        id
    }

    pub fn unread_count(&self) -> usize {
        self.items.iter().filter(|item| !item.read).count()
    }

    pub fn visible_items(&self) -> Vec<&NotificationItem> {
        match self.filter {
            NotificationFilterTab::All => self.items.iter().collect(),
            NotificationFilterTab::Unread => self.items.iter().filter(|item| !item.read).collect(),
        }
    }

    pub fn mark_read(&mut self, id: u64) -> bool {
        let Some(item) = self.items.iter_mut().find(|item| item.id == id) else {
            return false;
        };
        if item.read {
            return false;
        }
        item.read = true;
        true
    }

    pub fn mark_all_read(&mut self) -> bool {
        let mut changed = false;
        for item in &mut self.items {
            if !item.read {
                item.read = true;
                changed = true;
            }
        }
        changed
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let prev_len = self.items.len();
        self.items.retain(|item| item.id != id);
        self.items.len() != prev_len
    }

    pub fn clear_all(&mut self) -> bool {
        if self.items.is_empty() {
            false
        } else {
            self.items.clear();
            true
        }
    }
}

pub fn format_relative_time(age_secs: u64) -> String {
    if age_secs < 60 {
        "just now".to_string()
    } else if age_secs < 3_600 {
        format!("{}m ago", age_secs / 60)
    } else if age_secs < 86_400 {
        format!("{}h ago", age_secs / 3_600)
    } else {
        format!("{}d ago", age_secs / 86_400)
    }
}

pub fn notifications_tooltip(unread: usize) -> String {
    if unread == 0 {
        "Notifications".to_string()
    } else {
        format!("Notifications ({unread} unread)")
    }
}

pub fn format_notification_copy_payload(item: &NotificationItem) -> String {
    format!("{}: {}", item.title, item.message)
}

pub struct NotificationDrawerCallbacks {
    pub on_close: ShellDrawerVoidCallback,
    pub on_select_filter: ShellDrawerFilterCallback,
    pub on_mark_read: ShellDrawerIdCallback,
    pub on_mark_all_read: ShellDrawerVoidCallback,
    pub on_remove: ShellDrawerIdCallback,
    pub on_clear_all: ShellDrawerVoidCallback,
    pub on_copy: ShellDrawerTextCallback,
}

pub struct ProfileDrawerCallbacks {
    pub on_close: ShellDrawerVoidCallback,
    pub on_switch_cluster: ShellDrawerTextCallback,
    pub on_disconnect_cluster: ShellDrawerTextCallback,
    pub on_edit_cluster: ShellDrawerTextCallback,
    pub on_add_cluster: ShellDrawerVoidCallback,
    pub on_refresh: ShellDrawerVoidCallback,
    pub on_open_settings: ShellDrawerVoidCallback,
}

fn current_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub fn render_notification_sheet_title(
    state: &NotificationCenterState,
    on_mark_all_read: ShellDrawerVoidCallback,
    on_clear_all: ShellDrawerVoidCallback,
) -> AnyElement {
    let unread = state.unread_count();
    let total = state.items.len();

    div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .pr_2()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child("Notifications")
                .when(unread > 0, |el| {
                    el.child(
                        Badge::new(format!("{unread}"))
                            .tone(StatusTone::Danger)
                            .size(BadgeSize::Sm)
                            .tabular(true),
                    )
                }),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(
                    Button::new("notifications-mark-all-read-btn", "Mark read")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm)
                        .disabled(unread == 0)
                        .on_click(move |_, window, cx| {
                            on_mark_all_read(window, cx);
                        }),
                )
                .child(
                    Button::new("notifications-clear-all-btn", "Clear")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm)
                        .disabled(total == 0)
                        .on_click(move |_, window, cx| {
                            on_clear_all(window, cx);
                        }),
                ),
        )
        .into_any_element()
}

pub fn render_notification_drawer(
    state: &NotificationCenterState,
    _window_width: f32,
    theme: &OrbitTheme,
    callbacks: NotificationDrawerCallbacks,
) -> AnyElement {
    let unread = state.unread_count();
    let total = state.items.len();
    let now_secs = current_unix_secs();

    let selected_idx = match state.filter {
        NotificationFilterTab::All => 0,
        NotificationFilterTab::Unread => 1,
    };
    let on_select_filter = callbacks.on_select_filter.clone();
    let filter_bar = div()
        .w_full()
        .px_3()
        .border_b_1()
        .border_color(theme.border.default)
        .child(
            TabBar::new("notifications-filter-tabs")
                .underline()
                .selected_index(selected_idx)
                .on_click(move |ix, window, cx| {
                    let tab = if *ix == 1 {
                        NotificationFilterTab::Unread
                    } else {
                        NotificationFilterTab::All
                    };
                    on_select_filter(tab, window, cx);
                })
                .child(Tab::new().label(format!("All ({total})")))
                .child(Tab::new().label(format!("Unread ({unread})"))),
        )
        .into_any_element();

    let visible = state.visible_items();
    let body = if visible.is_empty() {
        let (empty_icon, empty_title, empty_subtitle) = match state.filter {
            NotificationFilterTab::All => (
                Icon::BellOff,
                "No notifications yet",
                "Cluster errors, workload actions, and exports will appear here.",
            ),
            NotificationFilterTab::Unread => (
                Icon::Check,
                "All caught up",
                "Every notification has been marked as read.",
            ),
        };
        div()
            .id("notifications-empty-state")
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .px_6()
            .child(
                EmptyState::new(empty_title)
                    .icon(render_icon(empty_icon, px(20.0), theme.text.muted))
                    .description(empty_subtitle)
                    .compact(true),
            )
            .into_any_element()
    } else {
        div()
            .id("notifications-list")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .children(visible.into_iter().map(|item| {
                let (sev_icon, sev_color, sev_bg) = match item.severity {
                    NotificationSeverity::Info => (
                        Icon::Info,
                        theme.semantic.info.solid,
                        theme.semantic.info.soft,
                    ),
                    NotificationSeverity::Success => (
                        Icon::CheckCircle2,
                        theme.semantic.success.solid,
                        theme.semantic.success.soft,
                    ),
                    NotificationSeverity::Warning => (
                        Icon::AlertTriangle,
                        theme.semantic.warning.solid,
                        theme.semantic.warning.soft,
                    ),
                    NotificationSeverity::Error => (
                        Icon::AlertCircle,
                        theme.semantic.danger.solid,
                        theme.semantic.danger.soft,
                    ),
                };

                let age_secs = now_secs.saturating_sub(item.timestamp_secs);
                let rel_time = format_relative_time(age_secs);
                let item_id = item.id;
                let copy_payload = format_notification_copy_payload(item);
                let on_mark_read = callbacks.on_mark_read.clone();
                let on_remove = callbacks.on_remove.clone();
                let on_copy = callbacks.on_copy.clone();

                div()
                    .id(("notification-item", item_id))
                    .w_full()
                    .p_3()
                    .rounded(theme.style.radius_control)
                    .border_1()
                    .border_color(if item.read {
                        theme.border.default
                    } else {
                        theme.border.strong
                    })
                    .bg(if item.read {
                        theme.surface.bg_panel
                    } else {
                        theme.surface.bg_hover
                    })
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.surface.bg_hover))
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        cx.stop_propagation();
                        on_mark_read(item_id, window, cx);
                    })
                    .flex()
                    .items_start()
                    .gap_2p5()
                    .child(
                        div()
                            .w(px(24.0))
                            .h(px(24.0))
                            .rounded(theme.style.radius_control)
                            .bg(sev_bg)
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_shrink_0()
                            .child(render_icon(sev_icon, px(13.0), sev_color)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_1p5()
                                            .min_w_0()
                                            .when(!item.read, |el| {
                                                el.child(
                                                    div()
                                                        .w(px(6.0))
                                                        .h(px(6.0))
                                                        .rounded_full()
                                                        .flex_shrink_0()
                                                        .bg(theme.accent.accent),
                                                )
                                            })
                                            .child(
                                                apply_text_step(div(), theme.typography.size_xs)
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(theme.text.primary)
                                                    .truncate()
                                                    .child(item.title.clone()),
                                            ),
                                    )
                                    .child(
                                        apply_text_step(div(), theme.typography.size_3xs)
                                            .text_color(theme.text.muted)
                                            .flex_shrink_0()
                                            .child(rel_time),
                                    ),
                            )
                            .child(
                                apply_text_step(div(), theme.typography.size_xs)
                                    .text_color(theme.text.secondary)
                                    .child(item.message.clone()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .flex_shrink_0()
                            .child(
                                div()
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .child(
                                        CopyButton::new(("notification-copy-btn", item_id))
                                            .value(copy_payload)
                                            .icon(render_icon(
                                                Icon::Copy,
                                                px(12.0),
                                                theme.text.secondary,
                                            ))
                                            .tooltip("Copy")
                                            .size(ButtonSize::Xs)
                                            .on_copied(move |copied, window, cx| {
                                                on_copy(copied.to_string(), window, cx);
                                            }),
                                    ),
                            )
                            .child(
                                div()
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .child(
                                        Button::icon(
                                            ("notification-remove-btn", item_id),
                                            render_icon(Icon::X, px(12.0), theme.text.secondary),
                                        )
                                        .variant(ButtonVariant::Ghost)
                                        .size(ButtonSize::Xs)
                                        .tooltip(Tooltip::new("Remove"))
                                        .on_click(move |_, window, cx| {
                                            on_remove(item_id, window, cx);
                                        }),
                                    ),
                            ),
                    )
            }))
            .into_any_element()
    };

    div()
        .id("notifications-drawer-panel")
        .size_full()
        .flex()
        .flex_col()
        .min_h_0()
        .child(filter_bar)
        .child(body)
        .into_any_element()
}

pub fn render_profile_sheet_title(profile: Option<&UserProfileInfo>) -> AnyElement {
    let k8s_version = profile
        .and_then(|p| p.k8s_version.as_ref())
        .filter(|v| !v.trim().is_empty())
        .cloned();

    div()
        .flex()
        .items_center()
        .gap_2()
        .child("User Profile")
        .when_some(k8s_version, |el, version| {
            el.child(
                Badge::new(version)
                    .tone(StatusTone::Neutral)
                    .size(BadgeSize::Sm),
            )
        })
        .into_any_element()
}

pub fn render_profile_drawer(
    profile: Option<&UserProfileInfo>,
    clusters: &[ClusterInfo],
    active_cluster_id: Option<&str>,
    _window_width: f32,
    theme: &OrbitTheme,
    callbacks: ProfileDrawerCallbacks,
) -> AnyElement {
    let identity_section = {
        let card_content = if let Some(p) = profile {
            let user_name = p
                .user_name
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or("Default Identity")
                .to_string();
            let active_context = p
                .active_context
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or("—")
                .to_string();
            let cluster_name = p
                .cluster_name
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or("—")
                .to_string();
            let server_url = p
                .server_url
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or("—")
                .to_string();

            div()
                .w_full()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .min_w_0()
                                .child(render_icon(Icon::User, px(15.0), theme.text.secondary))
                                .child(
                                    apply_text_step(div(), theme.typography.size_sm)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text.primary)
                                        .truncate()
                                        .child(user_name),
                                ),
                        )
                        .child(
                            Badge::new(p.auth_type.clone())
                                .tone(StatusTone::Info)
                                .size(BadgeSize::Sm),
                        ),
                )
                .child(
                    DescriptionList::new()
                        .columns(1)
                        .bordered(true)
                        .compact(true)
                        .item(
                            DescriptionItem::new("Context").value_element(
                                apply_text_step(div(), theme.typography.size_xs)
                                    .font(theme.typography.mono_font(FontWeight::NORMAL))
                                    .text_color(theme.text.primary)
                                    .truncate()
                                    .child(active_context),
                            ),
                        )
                        .item(DescriptionItem::new("Cluster").value_text(cluster_name))
                        .item(
                            DescriptionItem::new("Server").value_element(
                                apply_text_step(div(), theme.typography.size_xs)
                                    .font(theme.typography.mono_font(FontWeight::NORMAL))
                                    .text_color(theme.text.primary)
                                    .truncate()
                                    .child(server_url),
                            ),
                        ),
                )
                .into_any_element()
        } else {
            div()
                .w_full()
                .p_3()
                .rounded(theme.style.radius_control)
                .bg(theme.surface.bg_panel)
                .border_1()
                .border_color(theme.border.default)
                .child(
                    apply_text_step(div(), theme.typography.size_xs)
                        .text_color(theme.text.muted)
                        .child("Not connected to a cluster. Select a cluster below to load identity details."),
                )
                .into_any_element()
        };

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                apply_text_step(div(), theme.typography.size_2xs)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text.muted)
                    .child("ACTIVE IDENTITY"),
            )
            .child(card_content)
    };

    let kubeconfig_paths = profile
        .map(|p| p.kubeconfig_paths.clone())
        .unwrap_or_default();

    let kubeconfig_section = div()
        .w_full()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            apply_text_step(div(), theme.typography.size_2xs)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text.muted)
                .child("KUBECONFIG PATHS"),
        )
        .child(if kubeconfig_paths.is_empty() {
            apply_text_step(div(), theme.typography.size_xs)
                .text_color(theme.text.muted)
                .child("No kubeconfig paths loaded.")
                .into_any_element()
        } else {
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap_1p5()
                .children(kubeconfig_paths.into_iter().map(|path| {
                    div()
                        .w_full()
                        .px_2p5()
                        .py_1p5()
                        .rounded(theme.style.radius_control)
                        .bg(theme.surface.bg_panel)
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(render_icon(Icon::FileText, px(13.0), theme.text.muted))
                        .child(
                            apply_text_step(div(), theme.typography.size_xs)
                                .font(theme.typography.mono_font(FontWeight::NORMAL))
                                .text_color(theme.text.secondary)
                                .truncate()
                                .child(path),
                        )
                }))
                .into_any_element()
        });

    let on_add_cluster = callbacks.on_add_cluster.clone();
    let clusters_section = div()
        .w_full()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    apply_text_step(div(), theme.typography.size_2xs)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text.muted)
                        .child(format!("AVAILABLE CLUSTERS ({})", clusters.len())),
                )
                .child(
                    Button::new("profile-add-cluster-btn", "Add Cluster")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm)
                        .on_click(move |_, window, cx| {
                            on_add_cluster(window, cx);
                        }),
                ),
        )
        .child(if clusters.is_empty() {
            apply_text_step(div(), theme.typography.size_xs)
                .text_color(theme.text.muted)
                .child("No kubeconfig contexts available.")
                .into_any_element()
        } else {
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap_1()
                .children(clusters.iter().enumerate().map(|(idx, cluster)| {
                    let is_active = active_cluster_id == Some(cluster.id.as_str());
                    let is_connected = is_active || cluster.status == "healthy";
                    let display_name = cluster
                        .alias
                        .as_deref()
                        .filter(|s| !s.is_empty())
                        .unwrap_or(&cluster.name)
                        .to_string();
                    let cluster_id = cluster.id.clone();
                    let disconnect_cluster_id = cluster.id.clone();
                    let edit_cluster_id = cluster.id.clone();
                    let color_dot = cluster
                        .color
                        .as_deref()
                        .and_then(crate::components::parse_hex_color);
                    let on_switch = callbacks.on_switch_cluster.clone();
                    let on_disconnect = callbacks.on_disconnect_cluster.clone();
                    let on_edit = callbacks.on_edit_cluster.clone();

                    div()
                        .id(("profile-cluster-row", idx))
                        .w_full()
                        .px_2p5()
                        .py_2()
                        .rounded(theme.style.radius_control)
                        .border_1()
                        .border_color(if is_active {
                            theme.accent.accent
                        } else {
                            theme.border.default
                        })
                        .bg(if is_active {
                            theme.accent.soft
                        } else {
                            theme.surface.bg_panel
                        })
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.surface.bg_hover))
                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            cx.stop_propagation();
                            on_switch(cluster_id.clone(), window, cx);
                        })
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .min_w_0()
                                .when(is_connected, |el| {
                                    el.child(
                                        div()
                                            .size(px(6.0))
                                            .rounded_full()
                                            .flex_shrink_0()
                                            .bg(theme.semantic.success.solid),
                                    )
                                })
                                .when_some(color_dot, |el, dot| {
                                    el.child(
                                        div()
                                            .size(px(8.0))
                                            .rounded_full()
                                            .flex_shrink_0()
                                            .bg(dot),
                                    )
                                })
                                .child(render_icon(
                                    Icon::Server,
                                    px(13.0),
                                    if is_active {
                                        theme.accent.accent
                                    } else {
                                        theme.text.muted
                                    },
                                ))
                                .child(
                                    apply_text_step(div(), theme.typography.size_xs)
                                        .font_weight(if is_active {
                                            FontWeight::SEMIBOLD
                                        } else {
                                            FontWeight::MEDIUM
                                        })
                                        .text_color(theme.text.primary)
                                        .truncate()
                                        .child(display_name),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .flex_shrink_0()
                                .when(is_active, |el| {
                                    el.child(
                                        Badge::new("Active")
                                            .tone(StatusTone::Info)
                                            .size(BadgeSize::Sm),
                                    )
                                })
                                .when(!is_active && is_connected, |el| {
                                    el.child(
                                        Badge::new("Connected")
                                            .tone(StatusTone::Success)
                                            .size(BadgeSize::Sm),
                                    )
                                })
                                .when(is_connected, |el| {
                                    el.child(
                                        div()
                                            .id(("profile-disconnect-cluster-btn", idx))
                                            .p_1()
                                            .rounded(theme.style.radius_control)
                                            .cursor_pointer()
                                            .hover(|s| s.bg(theme.surface.bg_hover))
                                            .tooltip(|window, cx| {
                                                crate::components::tooltip::TextTooltip::new(
                                                    "Disconnect cluster",
                                                )
                                                .build(window, cx)
                                            })
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                move |_, window, cx| {
                                                    cx.stop_propagation();
                                                    on_disconnect(
                                                        disconnect_cluster_id.clone(),
                                                        window,
                                                        cx,
                                                    );
                                                },
                                            )
                                            .child(render_icon(
                                                Icon::Unplug,
                                                px(12.0),
                                                theme.text.muted,
                                            )),
                                    )
                                })
                                .child(
                                    div()
                                        .id(("profile-edit-cluster-btn", idx))
                                        .p_1()
                                        .rounded(theme.style.radius_control)
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme.surface.bg_hover))
                                        .tooltip(|window, cx| {
                                            crate::components::tooltip::TextTooltip::new(
                                                "Edit cluster",
                                            )
                                            .build(window, cx)
                                        })
                                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                                            cx.stop_propagation();
                                            on_edit(edit_cluster_id.clone(), window, cx);
                                        })
                                        .child(render_icon(
                                            Icon::Pencil,
                                            px(12.0),
                                            theme.text.muted,
                                        )),
                                ),
                        )
                }))
                .into_any_element()
        });

    let body = div()
        .id("profile-drawer-body")
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_y_scroll()
        .p_4()
        .flex()
        .flex_col()
        .gap_5()
        .child(identity_section)
        .child(kubeconfig_section)
        .child(clusters_section)
        .into_any_element();

    let on_refresh = callbacks.on_refresh;
    let on_open_settings = callbacks.on_open_settings;
    let footer = div()
        .w_full()
        .px_4()
        .py_3()
        .border_t_1()
        .border_color(theme.border.default)
        .bg(theme.surface.bg_panel)
        .flex()
        .items_center()
        .justify_end()
        .gap_2()
        .child(
            Button::new("profile-refresh-btn", "Refresh")
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Sm)
                .on_click(move |_, window, cx| {
                    on_refresh(window, cx);
                }),
        )
        .child(
            Button::new("profile-settings-btn", "Settings")
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Sm)
                .on_click(move |_, window, cx| {
                    on_open_settings(window, cx);
                }),
        )
        .into_any_element();

    div()
        .id("profile-drawer-panel")
        .size_full()
        .flex()
        .flex_col()
        .min_h_0()
        .child(body)
        .child(footer)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_active_shell_drawer_toggle_and_mutual_exclusion() {
        let mut drawer = ActiveShellDrawer::default();
        assert_eq!(drawer, ActiveShellDrawer::None);
        assert!(!drawer.close());

        drawer.toggle(ActiveShellDrawer::Notifications);
        assert_eq!(drawer, ActiveShellDrawer::Notifications);

        drawer.toggle(ActiveShellDrawer::UserProfile);
        assert_eq!(drawer, ActiveShellDrawer::UserProfile);

        drawer.toggle(ActiveShellDrawer::UserProfile);
        assert_eq!(drawer, ActiveShellDrawer::None);

        drawer.toggle(ActiveShellDrawer::Notifications);
        assert!(drawer.close());
        assert_eq!(drawer, ActiveShellDrawer::None);
        assert!(!drawer.close());
    }

    #[test]
    fn test_notification_center_push_unread_mark_read_remove_and_cap() {
        let mut state = NotificationCenterState::default();
        assert_eq!(state.unread_count(), 0);
        assert!(state.visible_items().is_empty());

        let first_id = state.push(NotificationSeverity::Info, "First", "Msg 1", 100);
        let second_id = state.push(NotificationSeverity::Error, "Second", "Msg 2", 200);
        assert_eq!(state.items.len(), 2);
        assert_eq!(state.items[0].id, second_id);
        assert_eq!(state.items[1].id, first_id);
        assert_eq!(state.unread_count(), 2);

        assert!(state.mark_read(first_id));
        assert!(!state.mark_read(first_id));
        assert_eq!(state.unread_count(), 1);

        state.filter = NotificationFilterTab::Unread;
        let unread_visible = state.visible_items();
        assert_eq!(unread_visible.len(), 1);
        assert_eq!(unread_visible[0].id, second_id);

        assert!(state.mark_all_read());
        assert_eq!(state.unread_count(), 0);
        assert!(!state.mark_all_read());

        assert!(state.remove(first_id));
        assert!(!state.remove(first_id));
        assert_eq!(state.items.len(), 1);

        assert!(state.clear_all());
        assert!(state.items.is_empty());
        assert!(!state.clear_all());

        for idx in 0..(MAX_NOTIFICATIONS + 15) {
            state.push(
                NotificationSeverity::Success,
                format!("Item {idx}"),
                "body",
                idx as u64,
            );
        }
        assert_eq!(state.items.len(), MAX_NOTIFICATIONS);
        assert_eq!(
            state.items[0].title,
            format!("Item {}", MAX_NOTIFICATIONS + 14)
        );
    }

    #[test]
    fn test_format_relative_time_buckets() {
        assert_eq!(format_relative_time(0), "just now");
        assert_eq!(format_relative_time(59), "just now");
        assert_eq!(format_relative_time(120), "2m ago");
        assert_eq!(format_relative_time(7_200), "2h ago");
        assert_eq!(format_relative_time(172_800), "2d ago");
    }

    #[test]
    fn test_notification_button_tooltip_reflects_unread_count() {
        assert_eq!(notifications_tooltip(0), "Notifications");
        assert_eq!(notifications_tooltip(3), "Notifications (3 unread)");
    }

    #[test]
    fn test_format_notification_copy_payload_joins_title_and_message() {
        let item = NotificationItem {
            id: 1,
            title: "Deployment Scaled".to_string(),
            message: "api scaled to 3 replicas".to_string(),
            severity: NotificationSeverity::Success,
            timestamp_secs: 100,
            read: false,
        };
        assert_eq!(
            format_notification_copy_payload(&item),
            "Deployment Scaled: api scaled to 3 replicas"
        );
    }

    #[gpui::test]
    fn test_notification_drawer_copy_button_does_not_mark_notification_read(
        cx: &mut gpui::TestAppContext,
    ) {
        use crate::theme::{AccentColor, SemanticColorsPreference, ThemeMode, UiStyle};
        use gpui::WindowAppearance;
        use gpui::test::TestWindowExt as _;
        use std::cell::Cell;

        struct NotificationDrawerHarness {
            state: NotificationCenterState,
            marked_read: Rc<Cell<bool>>,
            copied: Rc<Cell<bool>>,
        }

        impl gpui::Render for NotificationDrawerHarness {
            fn render(
                &mut self,
                _window: &mut Window,
                _cx: &mut gpui::Context<Self>,
            ) -> impl IntoElement {
                let theme = OrbitTheme::resolve(
                    ThemeMode::Dark,
                    UiStyle::Flat,
                    AccentColor::Blue,
                    SemanticColorsPreference::default(),
                    WindowAppearance::Dark,
                );
                let marked_read = Rc::clone(&self.marked_read);
                let copied = Rc::clone(&self.copied);
                div().size_full().child(render_notification_drawer(
                    &self.state,
                    420.0,
                    &theme,
                    NotificationDrawerCallbacks {
                        on_close: Rc::new(|_, _| {}),
                        on_select_filter: Rc::new(|_, _, _| {}),
                        on_mark_read: Rc::new(move |_, _, _| marked_read.set(true)),
                        on_mark_all_read: Rc::new(|_, _| {}),
                        on_remove: Rc::new(|_, _, _| {}),
                        on_clear_all: Rc::new(|_, _| {}),
                        on_copy: Rc::new(move |_, _, _| copied.set(true)),
                    },
                ))
            }
        }

        let mut state = NotificationCenterState::default();
        state.push(
            NotificationSeverity::Info,
            "Deploy",
            "api ready",
            current_unix_secs(),
        );
        let marked_read = Rc::new(Cell::new(false));
        let copied = Rc::new(Cell::new(false));
        let marked_read_view = Rc::clone(&marked_read);
        let copied_view = Rc::clone(&copied);

        let opened = cx.update(|cx| {
            gpui::init(cx);
            let theme = OrbitTheme::resolve(
                ThemeMode::Dark,
                UiStyle::Flat,
                AccentColor::Blue,
                SemanticColorsPreference::default(),
                WindowAppearance::Dark,
            );
            crate::theme::kit_bridge::sync_kit_theme(&theme, cx);
            crate::theme::ui_bridge::sync_ui_theme(&theme, cx);
            gpui::open_window(gpui::WindowOptions::default(), cx, |_window, cx| {
                cx.new(|_| NotificationDrawerHarness {
                    state,
                    marked_read: marked_read_view,
                    copied: copied_view,
                })
            })
        });
        let Ok((window, _view)) = opened else {
            panic!("failed to open NotificationDrawerHarness window");
        };

        cx.update(|cx| {
            window
                .update(cx, |_, window, cx| {
                    window.render_frame(cx);
                })
                .expect("render notification drawer");
        });
        assert!(!marked_read.get());
        assert!(!copied.get());
    }

    #[gpui::test]
    fn test_notification_drawer_uses_gpui_kit_tabbar_and_empty_state(
        cx: &mut gpui::TestAppContext,
    ) {
        use gpui::test::TestWindowExt as _;

        struct EmptyNotificationsHarness {
            state: NotificationCenterState,
        }

        impl Render for EmptyNotificationsHarness {
            fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let theme = OrbitTheme::get(cx).clone();
                let title = render_notification_sheet_title(
                    &self.state,
                    Rc::new(|_, _| {}),
                    Rc::new(|_, _| {}),
                );
                let body = render_notification_drawer(
                    &self.state,
                    1200.0,
                    &theme,
                    NotificationDrawerCallbacks {
                        on_close: Rc::new(|_, _| {}),
                        on_select_filter: Rc::new(|_, _, _| {}),
                        on_mark_read: Rc::new(|_, _, _| {}),
                        on_mark_all_read: Rc::new(|_, _| {}),
                        on_remove: Rc::new(|_, _, _| {}),
                        on_clear_all: Rc::new(|_, _| {}),
                        on_copy: Rc::new(|_, _, _| {}),
                    },
                );
                div().size_full().flex().flex_col().child(title).child(body)
            }
        }

        let opened = cx.update(|cx| {
            gpui::component::init(cx);
            let theme = OrbitTheme::from_config(
                &orbit_core::config::OrbitConfig::default(),
                gpui::WindowAppearance::Dark,
            );
            cx.set_global(theme.clone());
            crate::theme::kit_bridge::sync_kit_theme(&theme, cx);
            crate::theme::ui_bridge::sync_ui_theme(&theme, cx);
            gpui::open_window(gpui::WindowOptions::default(), cx, |_window, cx| {
                cx.new(|_| EmptyNotificationsHarness {
                    state: NotificationCenterState::default(),
                })
            })
        });
        let Ok((window, view)) = opened else {
            panic!("failed to open EmptyNotificationsHarness window");
        };

        cx.update(|cx| {
            window
                .update(cx, |_, window, cx| {
                    window.render_frame(cx);
                    view.update(cx, |harness, _| {
                        harness.state.filter = NotificationFilterTab::Unread;
                    });
                    window.render_frame(cx);
                })
                .expect("render empty notification drawer");
        });
    }

    #[gpui::test]
    fn test_profile_drawer_renders_identity_description_list_and_tags(
        cx: &mut gpui::TestAppContext,
    ) {
        use gpui::test::TestWindowExt as _;

        struct ProfileDrawerHarness {
            profile: Option<UserProfileInfo>,
        }

        impl Render for ProfileDrawerHarness {
            fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let theme = OrbitTheme::get(cx).clone();
                let title = render_profile_sheet_title(self.profile.as_ref());
                let body = render_profile_drawer(
                    self.profile.as_ref(),
                    &[],
                    None,
                    1200.0,
                    &theme,
                    ProfileDrawerCallbacks {
                        on_close: Rc::new(|_, _| {}),
                        on_switch_cluster: Rc::new(|_, _, _| {}),
                        on_disconnect_cluster: Rc::new(|_, _, _| {}),
                        on_edit_cluster: Rc::new(|_, _, _| {}),
                        on_add_cluster: Rc::new(|_, _| {}),
                        on_refresh: Rc::new(|_, _| {}),
                        on_open_settings: Rc::new(|_, _| {}),
                    },
                );
                div().size_full().flex().flex_col().child(title).child(body)
            }
        }

        let opened = cx.update(|cx| {
            gpui::component::init(cx);
            let theme = OrbitTheme::from_config(
                &orbit_core::config::OrbitConfig::default(),
                gpui::WindowAppearance::Dark,
            );
            cx.set_global(theme.clone());
            crate::theme::kit_bridge::sync_kit_theme(&theme, cx);
            crate::theme::ui_bridge::sync_ui_theme(&theme, cx);
            gpui::open_window(gpui::WindowOptions::default(), cx, |_window, cx| {
                cx.new(|_| ProfileDrawerHarness {
                    profile: Some(UserProfileInfo {
                        user_name: Some("admin".to_string()),
                        auth_type: "Client Certificate".to_string(),
                        active_context: Some("prod-us".to_string()),
                        cluster_name: Some("prod-cluster".to_string()),
                        server_url: Some("https://10.0.0.1:6443".to_string()),
                        k8s_version: Some("v1.31.0".to_string()),
                        kubeconfig_paths: vec!["~/.kube/config".to_string()],
                    }),
                })
            })
        });
        let Ok((window, view)) = opened else {
            panic!("failed to open ProfileDrawerHarness window");
        };

        cx.update(|cx| {
            window
                .update(cx, |_, window, cx| {
                    window.render_frame(cx);
                    view.update(cx, |harness, _| {
                        harness.profile = None;
                    });
                    window.render_frame(cx);
                })
                .expect("render profile drawer");
        });
    }
}
