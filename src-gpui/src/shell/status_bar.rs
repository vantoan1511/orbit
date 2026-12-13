use gpui::component::{ActiveTheme as _, status_bar::StatusBar};
use gpui::{
    Context, Entity, FontWeight, MouseButton, Subscription, WeakEntity, Window, div, prelude::*, px,
};
use lucide_icons::Icon;

use crate::OrbitShell;
use crate::app::{FRAME_BUDGET_MS, FrameProfileSnapshot, format_cluster_status};
use crate::icons::render_icon;
use crate::state::{ClusterConnectionState, TerminalEvent, TerminalStore};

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
        let Some(shell_entity) = self.shell.upgrade() else {
            return StatusBar::new().flex_shrink_0().into_any_element();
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

        let kit_theme = cx.theme();
        let dot_color = presentation.tone.kit_color(kit_theme);
        let label_color = kit_theme.foreground;
        let muted_color = kit_theme.muted_foreground;
        let active_bg = kit_theme.secondary_active;
        let hover_bg = kit_theme.secondary_hover;
        let badge_bg = kit_theme.secondary;
        let warning_color = kit_theme.warning;
        let icon_color: gpui::Rgba = if terminal_open {
            label_color.into()
        } else {
            muted_color.into()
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

        StatusBar::new()
            .flex_shrink_0()
            .left(terminal_button)
            .when_some(self.frame_profile, |bar, snap| {
                bar.right(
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
                )
            })
            .right(div().w(px(7.0)).h(px(7.0)).rounded_full().bg(dot_color))
            .right(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(label_color)
                    .child(presentation.pill_label),
            )
            .right(presentation.status_label)
            .when_some(k8s_version, |bar, ver| bar.right(format!("• {ver}")))
            .into_any_element()
    }
}
