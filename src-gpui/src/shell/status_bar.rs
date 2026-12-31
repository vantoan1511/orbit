use gpui::{
    Context, Entity, FontWeight, MouseButton, Subscription, WeakEntity, Window, div, prelude::*, px,
};
use lucide_icons::Icon;
use orbit_ui::{GlassSurface, GlassTier};

use crate::OrbitShell;
use crate::app::{FRAME_BUDGET_MS, FrameProfileSnapshot, format_cluster_status};
use crate::icons::render_icon;
use crate::state::{ClusterConnectionState, TerminalEvent, TerminalStore};
use crate::theme::{OrbitTheme, apply_text_step};

pub struct ShellStatusBarView {
    shell: WeakEntity<OrbitShell>,
    terminal_store: Entity<TerminalStore>,
    frame_profile: Option<FrameProfileSnapshot>,
    _terminal_sub: Subscription,
}

impl ShellStatusBarView {
    pub fn new(
        shell: WeakEntity<OrbitShell>,
        terminal_store: Entity<TerminalStore>,
        cx: &mut Context<Self>,
    ) -> Self {
        let _terminal_sub = cx.subscribe(&terminal_store, |_, _, event: &TerminalEvent, cx| {
            if *event == TerminalEvent::VisibilityOrCountChanged {
                cx.notify();
            }
        });
        Self {
            shell,
            terminal_store,
            frame_profile: None,
            _terminal_sub,
        }
    }

    pub fn set_frame_profile(
        &mut self,
        snapshot: Option<FrameProfileSnapshot>,
        cx: &mut Context<Self>,
    ) {
        if self.frame_profile != snapshot {
            self.frame_profile = snapshot;
            cx.notify();
        }
    }

    #[cfg(test)]
    pub fn frame_profile(&self) -> Option<FrameProfileSnapshot> {
        self.frame_profile
    }
}

impl Render for ShellStatusBarView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = OrbitTheme::get(cx).clone();
        let Some(shell_entity) = self.shell.upgrade() else {
            return GlassSurface::with_tier(GlassTier::Subtle)
                .h(px(24.0))
                .w_full()
                .radius(px(0.0))
                .flex_shrink_0()
                .into_any_element();
        };

        let (presentation, k8s_version) = {
            let shell = shell_entity.read(cx);
            let presentation = format_cluster_status(&shell.state);
            let k8s_version = match &shell.state.connection_state {
                ClusterConnectionState::Connected { k8s_version, .. } => k8s_version.clone(),
                _ => None,
            };
            (presentation, k8s_version)
        };

        let (session_count, terminal_open) = {
            let term = &self.terminal_store.read(cx).state;
            (term.sessions.len(), term.is_open)
        };

        let dot_color = match presentation.tone {
            crate::app::StatusTone::Success => theme.semantic.success.solid,
            crate::app::StatusTone::Warning => theme.semantic.warning.solid,
            crate::app::StatusTone::Danger => theme.semantic.danger.solid,
            crate::app::StatusTone::Muted => theme.text.muted,
        };
        let label_color = theme.text.primary;
        let muted_color = theme.text.muted;
        let active_bg = theme.accent.selection;
        let hover_bg = theme.surface.bg_hover;
        let badge_bg = theme.surface.control_bg;
        let warning_color = theme.semantic.warning.solid;
        let icon_color = if terminal_open {
            label_color
        } else {
            muted_color
        };

        let terminal_button = div()
            .id("status-bar-terminal-toggle")
            .flex()
            .flex_row()
            .items_center()
            .gap(px(5.0))
            .px(px(6.0))
            .py(px(2.0))
            .rounded(px(3.0))
            .cursor_pointer()
            .when(terminal_open, |el| el.bg(active_bg))
            .hover(move |s| s.bg(hover_bg))
            .text_color(if terminal_open {
                label_color
            } else {
                muted_color
            })
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                shell_entity.update(cx, |shell, cx| {
                    shell.toggle_terminal_panel(window, cx);
                });
            })
            .child(render_icon(Icon::Terminal, px(12.0), icon_color))
            .child("Terminal")
            .when(session_count > 0, |el| {
                el.child(
                    div()
                        .px(px(4.0))
                        .rounded(px(3.0))
                        .bg(badge_bg)
                        .text_color(label_color)
                        .child(format!("{session_count}")),
                )
            });

        let mut right_group = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0));

        if let Some(snap) = self.frame_profile {
            right_group = right_group.child(
                div()
                    .id("status-bar-frame-profile")
                    .px(px(5.0))
                    .py(px(1.0))
                    .rounded(px(3.0))
                    .bg(badge_bg)
                    .text_color(if snap.p95_ms > FRAME_BUDGET_MS {
                        warning_color
                    } else {
                        muted_color
                    })
                    .child(snap.format_badge()),
            );
        }

        right_group = right_group
            .child(div().w(px(7.0)).h(px(7.0)).rounded_full().bg(dot_color))
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(label_color)
                    .child(presentation.pill_label),
            )
            .child(presentation.status_label)
            .when_some(k8s_version, |el, ver| el.child(format!("• {ver}")));

        GlassSurface::with_tier(GlassTier::Subtle)
            .h(px(24.0))
            .w_full()
            .radius(px(0.0))
            .border_t_1()
            .border_color(theme.border.subtle)
            .px(px(8.0))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .flex_shrink_0()
            .child(
                apply_text_step(div(), theme.typography.size_3xs)
                    .text_color(muted_color)
                    .child(terminal_button),
            )
            .child(
                apply_text_step(div(), theme.typography.size_3xs)
                    .text_color(muted_color)
                    .child(right_group),
            )
            .into_any_element()
    }
}
