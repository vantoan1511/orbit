use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{AnyElement, Context, FontWeight, div, prelude::*};
use lucide_icons::Icon;
use orbit_core::kubernetes::models::ClusterCustomization;
use orbit_ui::{Button, ButtonSize, ButtonVariant};

use super::super::*;
use crate::components::ConfirmDialogCallback;
use crate::components::confirm_dialog::{render_dialog_footer, render_dialog_header};
use crate::state::SafeModeUnlockPreset;
use crate::theme::{OrbitTheme, apply_text_step};

impl OrbitShell {
    pub(crate) fn is_cluster_safe_mode(&self, cluster_id: &str) -> bool {
        self.state
            .clusters
            .iter()
            .find(|cluster| cluster.id == cluster_id)
            .is_some_and(|cluster| cluster.safe_mode)
    }

    pub(crate) fn is_active_cluster_safe_mode(&self) -> bool {
        self.state
            .active_cluster_id
            .as_deref()
            .is_some_and(|id| self.is_cluster_safe_mode(id))
    }

    pub(crate) fn is_cluster_write_locked(&self, cluster_id: &str) -> bool {
        self.safe_mode.is_write_locked(
            cluster_id,
            self.is_cluster_safe_mode(cluster_id),
            Instant::now(),
        )
    }

    pub(crate) fn active_cluster_safe_mode_remaining(&self) -> Option<Duration> {
        let cluster_id = self.state.active_cluster_id.as_deref()?;
        if !self.is_cluster_safe_mode(cluster_id) {
            return None;
        }
        self.safe_mode.remaining_unlock(cluster_id, Instant::now())
    }

    pub(crate) fn guard_safe_mode_action(
        &mut self,
        action_summary: impl Into<String>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(cluster_id) = self.state.active_cluster_id.clone() else {
            return true;
        };
        if !self.is_cluster_write_locked(&cluster_id) {
            return true;
        }
        let cluster_name = self.state.cluster_display_name(&cluster_id);
        self.open_safe_mode_unlock_modal(cluster_id, cluster_name, Some(action_summary.into()), cx);
        false
    }

    pub(crate) fn open_safe_mode_unlock_modal(
        &mut self,
        cluster_id: String,
        cluster_name: String,
        blocked_action: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.state.close_dropdown();
        self.resources.namespaces.close_all_dropdowns();
        self.context_menu.close();
        self.safe_mode
            .open_modal(cluster_id, cluster_name, blocked_action);
        cx.notify();
    }

    pub(crate) fn open_active_cluster_safe_mode_unlock_modal(&mut self, cx: &mut Context<Self>) {
        let Some(cluster_id) = self.state.active_cluster_id.clone() else {
            return;
        };
        let cluster_name = self.state.cluster_display_name(&cluster_id);
        self.open_safe_mode_unlock_modal(cluster_id, cluster_name, None, cx);
    }

    pub(crate) fn close_safe_mode_unlock_modal(&mut self, cx: &mut Context<Self>) {
        self.safe_mode.close_modal();
        cx.notify();
    }

    pub(crate) fn select_safe_mode_unlock_preset(
        &mut self,
        preset: SafeModeUnlockPreset,
        cx: &mut Context<Self>,
    ) {
        self.safe_mode.select_preset(preset);
        cx.notify();
    }

    pub(crate) fn confirm_safe_mode_unlock(&mut self, cx: &mut Context<Self>) {
        let Some(modal) = self.safe_mode.modal.clone() else {
            return;
        };
        let generation =
            self.safe_mode
                .unlock(modal.cluster_id.clone(), modal.selected_preset, Instant::now());
        let cluster_name = modal.cluster_name;
        self.action_toast.show_info(
            "Safe Mode Unlocked",
            format!(
                "{cluster_name} unlocked for {}. Mutations are temporarily allowed.",
                modal.selected_preset.label()
            ),
        );

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let mut should_continue = false;
                let update_res = this.update(cx, |shell, cx| {
                    let still_active = shell
                        .safe_mode
                        .active_unlock
                        .as_ref()
                        .is_some_and(|session| session.generation == generation);
                    if !still_active {
                        return;
                    }
                    if let Some(expired_cluster_id) =
                        shell.safe_mode.expire_if_needed(Instant::now())
                    {
                        shell.close_pod_terminals_for_cluster(Some(&expired_cluster_id), cx);
                        shell.action_toast.show_info(
                            "Safe Mode Re-Locked",
                            format!("Production Safe Mode automatically re-locked for {cluster_name}."),
                        );
                        cx.notify();
                        return;
                    }
                    should_continue = true;
                    cx.notify();
                });
                if update_res.is_err() || !should_continue {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn lock_safe_mode_now(&mut self, cx: &mut Context<Self>) {
        let locked_cluster_id = self
            .safe_mode
            .active_unlock
            .as_ref()
            .map(|session| session.cluster_id.clone());
        if self.safe_mode.lock() {
            if let Some(ref cid) = locked_cluster_id {
                self.close_pod_terminals_for_cluster(Some(cid), cx);
            }
            let cluster_name = self
                .state
                .active_cluster_id
                .as_deref()
                .map(|id| self.state.cluster_display_name(id))
                .unwrap_or_else(|| "cluster".to_string());
            self.action_toast.show_info(
                "Safe Mode Re-Locked",
                format!("Production Safe Mode locked for {cluster_name}."),
            );
            cx.notify();
        }
    }

    pub(crate) fn toggle_cluster_safe_mode(
        &mut self,
        cluster_id: &str,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        let customization = if let Some(cluster) = self
            .state
            .clusters
            .iter_mut()
            .find(|cluster| cluster.id == cluster_id)
        {
            cluster.safe_mode = enabled;
            ClusterCustomization {
                alias: cluster.alias.clone(),
                tags: cluster.tags.clone(),
                color: cluster.color.clone(),
                description: cluster.description.clone(),
                safe_mode: enabled,
            }
        } else {
            ClusterCustomization {
                safe_mode: enabled,
                ..Default::default()
            }
        };

        // Turning Safe Mode off clears any active unlock; turning it on always starts locked.
        self.safe_mode.lock_cluster(cluster_id);
        if enabled {
            self.close_pod_terminals_for_cluster(Some(cluster_id), cx);
        }
        self.save_cluster_customization(cluster_id.to_string(), customization, cx);
    }

    pub(crate) fn render_safe_mode_unlock_dialog(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let modal = self.safe_mode.modal.as_ref()?;
        let theme = OrbitTheme::get(cx).clone();
        let selected_preset = modal.selected_preset;

        let close_entity = cx.entity().clone();
        let on_close: ConfirmDialogCallback = Rc::new(move |window, cx| {
            close_entity.update(cx, |shell, cx| {
                shell.close_safe_mode_unlock_modal(cx);
                shell.focus_handle.focus(window, cx);
            });
        });

        let submit_entity = cx.entity().clone();
        let on_submit: ConfirmDialogCallback = Rc::new(move |window, cx| {
            submit_entity.update(cx, |shell, cx| {
                shell.confirm_safe_mode_unlock(cx);
                shell.focus_handle.focus(window, cx);
            });
        });

        let preset_buttons = SafeModeUnlockPreset::ALL.into_iter().map(|preset| {
            let is_selected = preset == selected_preset;
            let entity = cx.entity().clone();
            Button::new(
                ("safe-mode-preset-btn", preset.duration().as_secs() as usize),
                preset.label(),
            )
            .variant(if is_selected {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Secondary
            })
            .size(ButtonSize::Sm)
            .on_click(move |_, _window, cx| {
                entity.update(cx, |shell, cx| {
                    shell.select_safe_mode_unlock_preset(preset, cx);
                });
            })
        });

        Some(
            div()
                .flex()
                .flex_col()
                .w_full()
                .child(render_dialog_header(
                    Icon::ShieldAlert,
                    theme.semantic.warning.solid,
                    "Unlock Production Safe Mode",
                    &theme,
                    Some(on_close.clone()),
                ))
                .child(
                    div()
                        .px_5()
                        .py_4()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(
                            div()
                                .px_3()
                                .py_2p5()
                                .rounded(theme.style.radius_control)
                                .bg(theme.surface.bg_panel)
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .text_xs()
                                        .child(div().text_color(theme.text.muted).child("Cluster"))
                                        .child(
                                            div()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(theme.text.primary)
                                                .truncate()
                                                .child(modal.cluster_name.clone()),
                                        ),
                                )
                                .when_some(modal.blocked_action.clone(), |el, action| {
                                    el.child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap_2()
                                            .text_xs()
                                            .child(
                                                div()
                                                    .text_color(theme.text.muted)
                                                    .child("Blocked action"),
                                            )
                                            .child(
                                                div()
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(theme.semantic.warning.solid)
                                                    .truncate()
                                                    .child(action),
                                            ),
                                    )
                                }),
                        )
                        .child(
                            apply_text_step(div(), theme.typography.size_xs)
                                .text_color(theme.text.secondary)
                                .child(
                                    "Temporarily allow mutating actions on this cluster. Safe Mode automatically re-locks when the timer expires or when you switch or disconnect clusters.",
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1p5()
                                .child(
                                    apply_text_step(div(), theme.typography.size_xs)
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.text.muted)
                                        .child("Duration"),
                                )
                                .child(div().flex().items_center().gap_2().children(preset_buttons)),
                        ),
                )
                .child(render_dialog_footer(
                    &format!("Unlock ({})", selected_preset.label()),
                    true,
                    false,
                    true,
                    &theme,
                    on_close,
                    on_submit,
                ))
                .into_any_element(),
        )
    }
}
